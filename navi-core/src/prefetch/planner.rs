use crate::models::RepeatMode;
use std::collections::HashSet;

/// Number of upcoming tracks in the playback queue to prefetch ahead of time.
pub const PREFETCH_WINDOW_SIZE: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrefetchPlan {
    /// Target track IDs in strict priority order (immediate next -> second -> third),
    /// excluding tracks already downloaded offline or already stored in the disk cache.
    pub desired_ordered: Vec<String>,
    /// Currently running prefetch tasks that are no longer in the 3-track window and must be cancelled.
    pub to_cancel: Vec<String>,
    /// Tracks in `desired_ordered` that are not yet running, in strict priority order.
    pub to_start: Vec<String>,
}

/// Pure, side-effect-free sliding-window prefetch planner.
///
/// - `effective_queue`: the actual playback order of track IDs (reflecting active shuffle order
///   and any user drag-and-drop edits).
/// - `current_index`: index of the currently playing track inside `effective_queue`.
/// - `repeat_mode`: `Off`, `All` (wraps around to start of queue), or `One`.
/// - `local_or_cached`: set of track IDs already downloaded offline OR already complete in disk cache.
/// - `in_flight`: track IDs currently being prefetched.
pub fn compute_prefetch_plan(
    effective_queue: &[String],
    current_index: Option<usize>,
    repeat_mode: RepeatMode,
    local_or_cached: &HashSet<String>,
    in_flight: &[String],
) -> PrefetchPlan {
    let Some(cur_idx) = current_index else {
        return PrefetchPlan {
            desired_ordered: vec![],
            to_cancel: in_flight.to_vec(),
            to_start: vec![],
        };
    };

    if effective_queue.is_empty() || cur_idx >= effective_queue.len() {
        return PrefetchPlan {
            desired_ordered: vec![],
            to_cancel: in_flight.to_vec(),
            to_start: vec![],
        };
    }

    let len = effective_queue.len();
    let mut upcoming_window: Vec<&str> = Vec::with_capacity(PREFETCH_WINDOW_SIZE);

    match repeat_mode {
        RepeatMode::Off => {
            for offset in 1..=PREFETCH_WINDOW_SIZE {
                let idx = cur_idx + offset;
                if idx < len {
                    let id = effective_queue[idx].as_str();
                    if !upcoming_window.contains(&id) {
                        upcoming_window.push(id);
                    }
                } else {
                    break;
                }
            }
        }
        RepeatMode::All => {
            // Wrap around the queue up to 3 distinct upcoming tracks (excluding current if len == 1)
            let max_steps = PREFETCH_WINDOW_SIZE.min(len.saturating_sub(1));
            for offset in 1..=max_steps {
                let idx = (cur_idx + offset) % len;
                let id = effective_queue[idx].as_str();
                if id != effective_queue[cur_idx].as_str() && !upcoming_window.contains(&id) {
                    upcoming_window.push(id);
                }
            }
        }
        RepeatMode::One => {
            // In Repeat-One, the current track repeats endlessly, and if the user manually skips
            // forward we still want the next up to 3 tracks ready if slots remain.
            // Current track is handled by progressive playback caching; we also keep up to 3 next
            // tracks only if current is already cached, or prioritize current if not yet local.
            let current_id = effective_queue[cur_idx].as_str();
            if !local_or_cached.contains(current_id) {
                upcoming_window.push(current_id);
            }
            for offset in 1..=PREFETCH_WINDOW_SIZE {
                if upcoming_window.len() >= PREFETCH_WINDOW_SIZE {
                    break;
                }
                let idx = cur_idx + offset;
                if idx < len {
                    let id = effective_queue[idx].as_str();
                    if !upcoming_window.contains(&id) {
                        upcoming_window.push(id);
                    }
                }
            }
        }
    }

    // Filter out tracks already downloaded offline or already present in disk cache,
    // preserving strict priority order (1st -> 2nd -> 3rd).
    let desired_ordered: Vec<String> = upcoming_window
        .into_iter()
        .filter(|id| !local_or_cached.contains(*id))
        .map(str::to_owned)
        .collect();

    let desired_set: HashSet<&str> = desired_ordered.iter().map(String::as_str).collect();
    let in_flight_set: HashSet<&str> = in_flight.iter().map(String::as_str).collect();

    let to_cancel: Vec<String> = in_flight
        .iter()
        .filter(|id| !desired_set.contains(id.as_str()))
        .cloned()
        .collect();

    let to_start: Vec<String> = desired_ordered
        .iter()
        .filter(|id| !in_flight_set.contains(id.as_str()))
        .cloned()
        .collect();

    PrefetchPlan {
        desired_ordered,
        to_cancel,
        to_start,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn queue(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|s| (*s).to_string()).collect()
    }

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn test_sliding_window_priority_and_advance() {
        let q = queue(&["t0", "t1", "t2", "t3", "t4", "t5"]);
        let local = set(&[]);

        // Playing t0 -> prefetches [t1, t2, t3] in exact order
        let p0 = compute_prefetch_plan(&q, Some(0), RepeatMode::Off, &local, &[]);
        assert_eq!(p0.desired_ordered, vec!["t1", "t2", "t3"]);
        assert_eq!(p0.to_start, vec!["t1", "t2", "t3"]);
        assert!(p0.to_cancel.is_empty());

        // Advance to t1 while t1 & t2 finished caching and t3 is still in-flight ->
        // new window is [t2, t3, t4]; t2 is already cached so desired is [t3, t4],
        // t3 stays in-flight (not cancelled!), and only the new "third" t4 starts!
        let local_after_t1 = set(&["t0", "t1", "t2"]);
        let in_flight = queue(&["t3"]);
        let p1 = compute_prefetch_plan(&q, Some(1), RepeatMode::Off, &local_after_t1, &in_flight);
        assert_eq!(p1.desired_ordered, vec!["t3", "t4"]);
        assert!(p1.to_cancel.is_empty());
        assert_eq!(p1.to_start, vec!["t4"]);
    }

    #[test]
    fn test_skips_already_downloaded_or_cached_tracks() {
        let q = queue(&["t0", "t1", "t2", "t3", "t4"]);
        // t1 is offline downloaded, t3 is already in cache -> only t2 needs prefetching
        let local = set(&["t1", "t3"]);
        let plan = compute_prefetch_plan(&q, Some(0), RepeatMode::Off, &local, &[]);
        assert_eq!(plan.desired_ordered, vec!["t2"]);
        assert_eq!(plan.to_start, vec!["t2"]);
    }

    #[test]
    fn test_repeat_all_wraps_around_end_of_queue() {
        let q = queue(&["t0", "t1", "t2", "t3"]);
        let local = set(&[]);

        // At last track t3 with RepeatMode::All -> wraps to [t0, t1, t2]
        let plan_all = compute_prefetch_plan(&q, Some(3), RepeatMode::All, &local, &[]);
        assert_eq!(plan_all.desired_ordered, vec!["t0", "t1", "t2"]);

        // With RepeatMode::Off at last track t3 -> nothing after t3
        let plan_off = compute_prefetch_plan(&q, Some(3), RepeatMode::Off, &local, &[]);
        assert!(plan_off.desired_ordered.is_empty());
    }

    #[test]
    fn test_queue_shuffle_or_reorder_cancels_obsolete_tasks() {
        let original_q = queue(&["t0", "t1", "t2", "t3", "t4", "t5"]);
        let local = set(&[]);
        let initial = compute_prefetch_plan(&original_q, Some(0), RepeatMode::Off, &local, &[]);
        assert_eq!(initial.to_start, vec!["t1", "t2", "t3"]);

        // User enables shuffle or drags tracks -> queue after t0 becomes [t0, t5, t2, t4, t1, t3]
        let shuffled_q = queue(&["t0", "t5", "t2", "t4", "t1", "t3"]);
        let in_flight = queue(&["t1", "t2", "t3"]);
        let updated =
            compute_prefetch_plan(&shuffled_q, Some(0), RepeatMode::Off, &local, &in_flight);

        // New window is [t5, t2, t4]: t1 & t3 must be cancelled, t2 kept, t5 & t4 started in priority order!
        assert_eq!(updated.desired_ordered, vec!["t5", "t2", "t4"]);
        assert_eq!(updated.to_cancel, vec!["t1", "t3"]);
        assert_eq!(updated.to_start, vec!["t5", "t4"]);
    }
}
