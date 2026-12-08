from __future__ import annotations

import hashlib
import logging
import os
import queue
import re
import secrets
import shutil
import subprocess
import threading
import time
import unicodedata
import uuid
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Optional

import requests
from fastapi import Depends, FastAPI, Header, HTTPException, Query
from mutagen.id3 import APIC, ID3, ID3NoHeaderError, TALB, TIT2, TPE1
from pydantic import BaseModel, Field
from ytmusicapi import YTMusic

logging.basicConfig(
    level=logging.INFO,
    format="%(asctime)s [%(levelname)s] %(name)s: %(message)s",
)
logger = logging.getLogger("musicflow-bridge")

MUSIC_DIR = Path(os.getenv("MUSIC_DIR", "/music")).resolve()
STAGING_DIR = Path(os.getenv("STAGING_DIR", "/work/staging")).resolve()
NAVIDROME_URL = os.getenv("NAVIDROME_URL", "http://navidrome:4533").rstrip("/")
NAVIDROME_SCAN_USER = os.getenv("NAVIDROME_SCAN_USER", "").strip()
NAVIDROME_SCAN_PASSWORD = os.getenv("NAVIDROME_SCAN_PASSWORD", "").strip()
AUDIO_FORMAT = os.getenv("AUDIO_FORMAT", "mp3").strip().lower() or "mp3"
AUDIO_BITRATE = os.getenv("AUDIO_BITRATE", "320k").strip() or "320k"

MUSIC_DIR.mkdir(parents=True, exist_ok=True)
STAGING_DIR.mkdir(parents=True, exist_ok=True)

app = FastAPI(title="MusicFlow Bridge API", version="1.0.0")

# Thread-safe state
_auth_cache: dict[str, float] = {}
_auth_cache_lock = threading.Lock()
AUTH_CACHE_TTL_SECS = 300.0

_jobs: dict[str, dict[str, Any]] = {}
_jobs_lock = threading.Lock()
_job_queue: queue.Queue[str] = queue.Queue()

_ytm_local = threading.local()

ALLOWED_SOURCE_URL_RE = re.compile(
    r"^https?://(?:(?:music\.|www\.)?youtube\.com/watch\?v=[A-Za-z0-9_-]{11}|youtu\.be/[A-Za-z0-9_-]{11}|open\.spotify\.com/track/[A-Za-z0-9]+)(?:[&#?].*)?$",
    re.IGNORECASE,
)


def get_ytmusic() -> YTMusic:
    client = getattr(_ytm_local, "client", None)
    if client is None:
        client = YTMusic()
        _ytm_local.client = client
    return client


def normalize_text(value: str) -> str:
    text = unicodedata.normalize("NFKD", value or "")
    text = "".join(ch for ch in text if not unicodedata.combining(ch))
    text = text.lower()
    # Strip common parenthetical suffixes like "(feat. ...)", "[Official Video]"
    text = re.sub(r"\([^)]*\)|\[[^\]]*\]", " ", text)
    text = re.sub(r"[^a-z0-9]+", " ", text).strip()
    return text


def sanitize_filename_part(value: str) -> str:
    cleaned = re.sub(r'[\\/:*?"<>|\r\n\t]+', " ", (value or "").strip())
    cleaned = re.sub(r"\s+", " ", cleaned).strip(" .")
    return cleaned[:100] if cleaned else "Unknown"


def upscale_ytm_thumbnail(url: str) -> str:
    if not url:
        return ""
    return re.sub(r"=w\d+-h\d+", "=w544-h544", url)


def subsonic_auth_params(username: str, password: str) -> dict[str, str]:
    salt = secrets.token_hex(6)
    token = hashlib.md5(f"{password}{salt}".encode("utf-8")).hexdigest()
    return {
        "u": username,
        "t": token,
        "s": salt,
        "v": "1.16.1",
        "c": "MusicFlowBridge",
        "f": "json",
    }


def verify_subsonic_credentials(
    u: Optional[str],
    t: Optional[str],
    s: Optional[str],
    v: Optional[str] = None,
    c: Optional[str] = None,
) -> dict[str, str]:
    if not u or not t or not s:
        raise HTTPException(status_code=401, detail="Missing Subsonic authentication headers")

    cache_key = f"{u}:{t}:{s}"
    now = time.monotonic()
    with _auth_cache_lock:
        exp = _auth_cache.get(cache_key)
        if exp and exp > now:
            return {"u": u, "t": t, "s": s, "v": v or "1.16.1", "c": c or "MusicFlow", "f": "json"}

    params = {
        "u": u,
        "t": t,
        "s": s,
        "v": v or "1.16.1",
        "c": c or "MusicFlow",
        "f": "json",
    }
    try:
        resp = requests.get(f"{NAVIDROME_URL}/rest/ping.view", params=params, timeout=6)
        resp.raise_for_status()
        payload = resp.json().get("subsonic-response", {})
        if payload.get("status") != "ok":
            raise HTTPException(status_code=401, detail="Invalid Navidrome credentials")
    except HTTPException:
        raise
    except Exception as exc:
        logger.warning("Navidrome auth check failed: %s", exc)
        raise HTTPException(status_code=502, detail="Unable to verify credentials with Navidrome")

    with _auth_cache_lock:
        if len(_auth_cache) > 1000:
            _auth_cache.clear()
        _auth_cache[cache_key] = now + AUTH_CACHE_TTL_SECS
    return params


def require_auth(
    x_subsonic_u: Optional[str] = Header(default=None),
    x_subsonic_t: Optional[str] = Header(default=None),
    x_subsonic_s: Optional[str] = Header(default=None),
    x_subsonic_v: Optional[str] = Header(default=None),
    x_subsonic_c: Optional[str] = Header(default=None),
    u: Optional[str] = Query(default=None),
    t: Optional[str] = Query(default=None),
    s: Optional[str] = Query(default=None),
) -> dict[str, str]:
    return verify_subsonic_credentials(
        u=x_subsonic_u or u,
        t=x_subsonic_t or t,
        s=x_subsonic_s or s,
        v=x_subsonic_v,
        c=x_subsonic_c,
    )


def navidrome_search_songs(query: str, auth_params: Optional[dict[str, str]] = None, limit: int = 20) -> list[dict[str, Any]]:
    params = dict(auth_params) if auth_params else None
    if params is None:
        if not NAVIDROME_SCAN_USER or not NAVIDROME_SCAN_PASSWORD:
            return []
        params = subsonic_auth_params(NAVIDROME_SCAN_USER, NAVIDROME_SCAN_PASSWORD)
    params.update({
        "query": query,
        "artistCount": "0",
        "albumCount": "0",
        "songCount": str(limit),
    })
    try:
        resp = requests.get(f"{NAVIDROME_URL}/rest/search3.view", params=params, timeout=6)
        resp.raise_for_status()
        body = resp.json().get("subsonic-response", {})
        if body.get("status") != "ok":
            return []
        return body.get("searchResult3", {}).get("song", []) or []
    except Exception as exc:
        logger.debug("Navidrome search3 failed for %r: %s", query, exc)
        return []


def match_song_in_list(title: str, artist: str, songs: list[dict[str, Any]]) -> Optional[str]:
    norm_title = normalize_text(title)
    norm_artist = normalize_text(artist)
    if not norm_title:
        return None
    artist_tokens = [tok for tok in norm_artist.split() if len(tok) >= 2]

    for song in songs:
        s_title = normalize_text(song.get("title", ""))
        s_artist = normalize_text(song.get("artist", ""))
        if not s_title:
            continue
        title_match = (s_title == norm_title) or (norm_title in s_title) or (s_title in norm_title)
        if not title_match:
            continue
        if not artist_tokens:
            return str(song.get("id"))
        if any(tok in s_artist for tok in artist_tokens):
            return str(song.get("id"))
    return None


def find_track_in_navidrome(title: str, artist: str, auth_params: Optional[dict[str, str]] = None) -> Optional[str]:
    queries = []
    if title and artist:
        queries.append(f"{title} {artist}")
    if title:
        queries.append(title)
    for q in queries:
        songs = navidrome_search_songs(q, auth_params=auth_params, limit=25)
        matched = match_song_in_list(title, artist, songs)
        if matched:
            return matched
    return None


def trigger_navidrome_scan_and_wait() -> None:
    if not NAVIDROME_SCAN_USER or not NAVIDROME_SCAN_PASSWORD:
        logger.warning("NAVIDROME_SCAN_USER/PASSWORD not configured; skipping startScan")
        return

    try:
        params = subsonic_auth_params(NAVIDROME_SCAN_USER, NAVIDROME_SCAN_PASSWORD)
        resp = requests.get(f"{NAVIDROME_URL}/rest/startScan.view", params=params, timeout=10)
        resp.raise_for_status()
        logger.info("Triggered Navidrome startScan: %s", resp.text[:200])
    except Exception as exc:
        logger.warning("Failed to trigger Navidrome startScan: %s", exc)
        return

    deadline = time.monotonic() + 45.0
    # Give Navidrome a moment to start scanning
    time.sleep(1.2)
    while time.monotonic() < deadline:
        try:
            params = subsonic_auth_params(NAVIDROME_SCAN_USER, NAVIDROME_SCAN_PASSWORD)
            resp = requests.get(f"{NAVIDROME_URL}/rest/getScanStatus.view", params=params, timeout=8)
            resp.raise_for_status()
            body = resp.json().get("subsonic-response", {})
            scan_status = body.get("scanStatus", {})
            if not scan_status.get("scanning", False):
                logger.info("Navidrome scan completed (count=%s)", scan_status.get("count"))
                return
        except Exception as exc:
            logger.debug("getScanStatus poll error: %s", exc)
            return
        time.sleep(1.2)


def ensure_mp3_tags_and_cover(
    mp3_path: Path,
    title: str,
    artist: str,
    album: str,
    cover_url: str,
) -> None:
    try:
        try:
            tags = ID3(str(mp3_path))
        except ID3NoHeaderError:
            tags = ID3()

        if title and "TIT2" not in tags:
            tags.add(TIT2(encoding=3, text=title))
        if artist and "TPE1" not in tags:
            tags.add(TPE1(encoding=3, text=artist))
        if album and "TALB" not in tags:
            tags.add(TALB(encoding=3, text=album))

        has_apic = any(k.startswith("APIC") for k in tags.keys())
        if not has_apic and cover_url:
            try:
                img_resp = requests.get(cover_url, timeout=10)
                if img_resp.ok and img_resp.content:
                    mime = img_resp.headers.get("Content-Type", "image/jpeg").split(";")[0].strip()
                    if not mime.startswith("image/"):
                        mime = "image/jpeg"
                    tags.add(
                        APIC(
                            encoding=3,
                            mime=mime,
                            type=3,
                            desc="Cover",
                            data=img_resp.content,
                        )
                    )
            except Exception as exc:
                logger.debug("Cover fetch fallback failed: %s", exc)

        tags.save(str(mp3_path), v2_version=3)
    except Exception as exc:
        logger.warning("Could not verify/patch ID3 tags for %s: %s", mp3_path, exc)


def download_with_spotdl(source_url: str, staging_dir: Path) -> tuple[Optional[Path], str]:
    cmd = [
        "spotdl",
        "download",
        source_url,
        "--ytm-data",
        "--format",
        AUDIO_FORMAT,
        "--bitrate",
        AUDIO_BITRATE,
        "--output",
        "{artists} - {title}.{output-ext}",
        "--overwrite",
        "force",
        "--simple-tui",
    ]
    logger.info("Running spotdl: %s", " ".join(cmd))
    proc = subprocess.run(
        cmd,
        cwd=str(staging_dir),
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=180,
    )
    out = (proc.stdout or "").strip()
    files = sorted(
        [p for p in staging_dir.rglob(f"*.{AUDIO_FORMAT}") if p.is_file() and p.stat().st_size > 10_000],
        key=lambda p: p.stat().st_mtime,
        reverse=True,
    )
    if proc.returncode == 0 and files:
        return files[0], out
    return None, out or f"spotdl exited with code {proc.returncode}"


def download_with_ytdlp_fallback(source_url: str, staging_dir: Path, filename_stem: str) -> tuple[Optional[Path], str]:
    target_tpl = str(staging_dir / f"{filename_stem}.%(ext)s")
    cmd = [
        "yt-dlp",
        "--no-playlist",
        "-f",
        "bestaudio/best",
        "-x",
        "--audio-format",
        AUDIO_FORMAT,
        "--audio-quality",
        "0",
        "--embed-thumbnail",
        "--add-metadata",
        "-o",
        target_tpl,
        source_url,
    ]
    logger.info("Running yt-dlp fallback for %s", source_url)
    proc = subprocess.run(
        cmd,
        cwd=str(staging_dir),
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        timeout=180,
    )
    out = (proc.stdout or "").strip()
    files = sorted(
        [p for p in staging_dir.rglob(f"*.{AUDIO_FORMAT}") if p.is_file() and p.stat().st_size > 10_000],
        key=lambda p: p.stat().st_mtime,
        reverse=True,
    )
    if proc.returncode == 0 and files:
        return files[0], out
    return None, out or f"yt-dlp exited with code {proc.returncode}"


def _update_job(job_id: str, **fields: Any) -> None:
    with _jobs_lock:
        if job_id in _jobs:
            _jobs[job_id].update(fields)
            _jobs[job_id]["updated_at"] = datetime.now(timezone.utc).isoformat()


def _worker_loop() -> None:
    while True:
        job_id = _job_queue.get()
        staging_dir = STAGING_DIR / job_id
        try:
            with _jobs_lock:
                job = dict(_jobs.get(job_id) or {})
            if not job:
                continue

            source_url = job["source_url"]
            title = job.get("title", "")
            artist = job.get("artist", "")
            album = job.get("album", "")
            cover_url = job.get("cover_url", "")

            _update_job(job_id, status="downloading", message="Download in corso con spotdl...")
            staging_dir.mkdir(parents=True, exist_ok=True)

            downloaded_file, log_out = download_with_spotdl(source_url, staging_dir)
            if downloaded_file is None:
                logger.warning("spotdl failed for job %s, trying yt-dlp fallback: %s", job_id, log_out[-300:])
                stem = f"{sanitize_filename_part(artist)} - {sanitize_filename_part(title)}"
                downloaded_file, fb_out = download_with_ytdlp_fallback(source_url, staging_dir, stem)
                if downloaded_file is None:
                    err_tail = (fb_out or log_out or "Download fallito").splitlines()[-1][:220]
                    _update_job(job_id, status="error", message="Errore download", error=err_tail)
                    continue

            if AUDIO_FORMAT == "mp3":
                ensure_mp3_tags_and_cover(downloaded_file, title, artist, album, cover_url)

            # Build clean target filename matching existing library convention
            safe_artist = sanitize_filename_part(artist)
            safe_title = sanitize_filename_part(title)
            if safe_artist != "Unknown" and safe_title != "Unknown":
                dest_name = f"{safe_artist} - {safe_title}.{AUDIO_FORMAT}"
            else:
                dest_name = downloaded_file.name

            dest_path = MUSIC_DIR / dest_name
            tmp_dest = MUSIC_DIR / f".{job_id}.{dest_name}.part"
            shutil.copy2(str(downloaded_file), str(tmp_dest))
            os.chmod(tmp_dest, 0o664)
            os.replace(str(tmp_dest), str(dest_path))
            logger.info("Saved track to %s (%d bytes)", dest_path, dest_path.stat().st_size)

            _update_job(
                job_id,
                status="scanning",
                message="Scansione libreria Navidrome...",
                file_name=dest_name,
            )

            trigger_navidrome_scan_and_wait()

            # Look up newly indexed Navidrome track ID (retry briefly while SQLite commits)
            matched_id: Optional[str] = None
            for _ in range(5):
                matched_id = find_track_in_navidrome(title, artist)
                if matched_id:
                    break
                time.sleep(1.0)

            _update_job(
                job_id,
                status="completed",
                message="Pronto per la riproduzione",
                matched_track_id=matched_id,
            )
            logger.info("Job %s completed (matched_track_id=%s)", job_id, matched_id)
        except Exception as exc:
            logger.exception("Unhandled error in download worker for job %s", job_id)
            _update_job(job_id, status="error", message="Errore interno", error=str(exc)[:220])
        finally:
            shutil.rmtree(staging_dir, ignore_errors=True)
            _job_queue.task_done()


_worker_thread = threading.Thread(target=_worker_loop, name="bridge-worker", daemon=True)
_worker_thread.start()


class DownloadRequest(BaseModel):
    id: str = Field(default="")
    source_url: str
    title: str
    artist: str = Field(default="")
    album: str = Field(default="")
    cover_url: str = Field(default="")


@app.get("/health")
def health():
    return {
        "ok": True,
        "service": "musicflow-bridge",
        "version": "1.0.0",
        "format": AUDIO_FORMAT,
        "bitrate": AUDIO_BITRATE,
    }


@app.get("/search")
def search_online(
    q: str = Query(..., min_length=1, max_length=200),
    limit: int = Query(default=10, ge=1, le=20),
    auth_params: dict[str, str] = Depends(require_auth),
):
    query = q.strip()
    if not query:
        return {"query": "", "results": []}

    try:
        ytm = get_ytmusic()
        raw_items = ytm.search(query, filter="songs", limit=limit) or []
    except Exception as exc:
        logger.warning("YTMusic search failed for %r: %s", query, exc)
        raise HTTPException(status_code=502, detail=f"Ricerca esterna non disponibile: {exc}")

    # Fetch local Navidrome candidates once to tag items already present in the library
    local_songs = navidrome_search_songs(query, auth_params=auth_params, limit=40)

    with _jobs_lock:
        jobs_snapshot = list(_jobs.values())

    seen_vids: set[str] = set()
    results: list[dict[str, Any]] = []
    for item in raw_items:
        vid = (item.get("videoId") or "").strip()
        if not vid or vid in seen_vids:
            continue
        seen_vids.add(vid)

        title = (item.get("title") or "").strip()
        if not title:
            continue
        artists = ", ".join(
            a.get("name", "").strip()
            for a in (item.get("artists") or [])
            if a.get("name")
        )
        album = ((item.get("album") or {}).get("name") or "").strip()
        duration_secs = int(item.get("duration_seconds") or 0)
        thumbs = item.get("thumbnails") or []
        cover_url = upscale_ytm_thumbnail(thumbs[-1].get("url", "")) if thumbs else ""
        source_url = f"https://music.youtube.com/watch?v={vid}"

        matched_track_id = match_song_in_list(title, artists, local_songs)
        already_in_library = matched_track_id is not None

        # Attach existing active/recent job status if present
        job_id = None
        job_status = None
        norm_key = f"{normalize_text(artists)}|{normalize_text(title)}"
        for j in reversed(jobs_snapshot):
            if j.get("source_url") == source_url or j.get("dedup_key") == norm_key:
                job_id = j["job_id"]
                job_status = j["status"]
                if not matched_track_id and j.get("matched_track_id"):
                    matched_track_id = j["matched_track_id"]
                    already_in_library = True
                break

        results.append(
            {
                "id": vid,
                "title": title,
                "artist": artists,
                "album": album,
                "duration_secs": duration_secs,
                "cover_url": cover_url,
                "source_url": source_url,
                "already_in_library": already_in_library,
                "matched_track_id": matched_track_id,
                "job_id": job_id,
                "job_status": job_status,
            }
        )
        if len(results) >= limit:
            break

    return {"query": query, "results": results}


@app.post("/downloads", status_code=202)
def enqueue_download(
    req: DownloadRequest,
    auth_params: dict[str, str] = Depends(require_auth),
):
    source_url = req.source_url.strip()
    if not ALLOWED_SOURCE_URL_RE.fullmatch(source_url):
        raise HTTPException(
            status_code=400,
            detail="URL brano non supportato. Sono consentiti solo link YouTube Music / Spotify.",
        )

    title = req.title.strip()
    artist = req.artist.strip()
    album = req.album.strip()
    cover_url = req.cover_url.strip()
    dedup_key = f"{normalize_text(artist)}|{normalize_text(title)}"

    # 1. Check if already active or recently completed in queue
    with _jobs_lock:
        for existing in reversed(list(_jobs.values())):
            same = existing["source_url"] == source_url or (
                dedup_key != "|" and existing["dedup_key"] == dedup_key
            )
            if same and existing["status"] in {"queued", "downloading", "scanning"}:
                return existing

    # 2. Check if already present in Navidrome library to avoid duplicate downloads
    existing_track_id = find_track_in_navidrome(title, artist, auth_params=auth_params)
    if existing_track_id:
        now_iso = datetime.now(timezone.utc).isoformat()
        job_id = uuid.uuid4().hex[:12]
        completed_job = {
            "job_id": job_id,
            "track_id": req.id or job_id,
            "source_url": source_url,
            "dedup_key": dedup_key,
            "title": title,
            "artist": artist,
            "album": album,
            "cover_url": cover_url,
            "status": "completed",
            "message": "Già presente nella libreria Navidrome",
            "error": None,
            "matched_track_id": existing_track_id,
            "file_name": None,
            "created_at": now_iso,
            "updated_at": now_iso,
        }
        with _jobs_lock:
            _jobs[job_id] = completed_job
        return completed_job

    now_iso = datetime.now(timezone.utc).isoformat()
    job_id = uuid.uuid4().hex[:12]
    job = {
        "job_id": job_id,
        "track_id": req.id or job_id,
        "source_url": source_url,
        "dedup_key": dedup_key,
        "title": title,
        "artist": artist,
        "album": album,
        "cover_url": cover_url,
        "status": "queued",
        "message": "In coda per il download...",
        "error": None,
        "matched_track_id": None,
        "file_name": None,
        "created_at": now_iso,
        "updated_at": now_iso,
    }
    with _jobs_lock:
        # Keep memory bounded to last 200 jobs
        if len(_jobs) >= 200:
            oldest_key = next(iter(_jobs))
            _jobs.pop(oldest_key, None)
        _jobs[job_id] = job

    _job_queue.put(job_id)
    return job


@app.get("/downloads/{job_id}")
def get_download_status(
    job_id: str,
    _: dict[str, str] = Depends(require_auth),
):
    with _jobs_lock:
        job = _jobs.get(job_id)
        if not job:
            raise HTTPException(status_code=404, detail="Job non trovato")
        return dict(job)


@app.get("/downloads")
def list_downloads(
    _: dict[str, str] = Depends(require_auth),
):
    with _jobs_lock:
        items = list(_jobs.values())
    items.sort(key=lambda x: x["created_at"], reverse=True)
    return {"jobs": items[:50]}
