//! aks-core: the object removal engine.
//!
//! This crate holds the engine itself (importing video, detecting objects,
//! removing them) and never prints to the terminal. Frontends such as
//! `aks-cli` call into it.
