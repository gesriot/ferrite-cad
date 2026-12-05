// SPDX-License-Identifier: MIT
//! Count the renderer's owned handles across pictures, including unkeyed geometry.
use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};

static BUFFERS: AtomicUsize = AtomicUsize::new(0);
static TEXTURES: AtomicUsize = AtomicUsize::new(0);

/// A device resource and the counter decremented when its owner releases it.
#[derive(Debug)]
pub struct Owned<T> {
    handle: T,
    counter: &'static AtomicUsize,
}

impl<T> Owned<T> {
    fn new(handle: T, counter: &'static AtomicUsize) -> Self {
        counter.fetch_add(1, Ordering::Relaxed);
        Self { handle, counter }
    }
}

impl<T> Deref for Owned<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.handle
    }
}

impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::Relaxed);
    }
}

pub(crate) type Buffer = Owned<wgpu::Buffer>;
/// Owned texture, including the offscreen equivalent of the window target.
pub type Texture = Owned<wgpu::Texture>;

pub(crate) fn owned_buffer(buffer: wgpu::Buffer) -> Buffer {
    Owned::new(buffer, &BUFFERS)
}

/// Track the window target with the same lifetime accounting as the model renderer.
pub fn owned_texture(texture: wgpu::Texture) -> Texture {
    Owned::new(texture, &TEXTURES)
}

/// Live buffers and textures after releases on every renderer in this process.
pub fn live_resources() -> (usize, usize) {
    (
        BUFFERS.load(Ordering::Relaxed),
        TEXTURES.load(Ordering::Relaxed),
    )
}
