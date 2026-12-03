pub mod auth;
pub mod client;
pub mod dto;

pub use auth::{compute_subsonic_token, generate_salt, SubsonicCredentials};
pub use client::SubsonicClient;
