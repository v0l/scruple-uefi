#![no_std]

extern crate alloc;

pub mod aes;
pub mod cache;
pub mod config;
pub mod fp;
pub mod superscalar;
pub mod vm;

pub use cache::Cache;
pub use vm::{DatasetRef, Vm};

#[cfg(test)]
extern crate std;

#[cfg(test)]
mod tests;
