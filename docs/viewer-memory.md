# Viewer memory stress measurements

## Driver entry on macOS

On Apple Silicon at `d24fc86c`, two release tests passed under the 1536 MiB
watchdog with static Open CASCADE, PlaneGCS and a required Metal device.
`interface_frame::tests::six_interface_frames_on_three_bodies` exercised tabs,
forms and egui layout. `tests::twenty_frames_of_one_document_read_nothing_and_upload_nothing`
drew a solved sketch and model twenty times on the device.

A third, temporary ignored test ran the viewer's event-loop constructor followed
by `App::new(event_loop.create_proxy(), None)`. With `--test-threads=1`, winit
0.30.13 stopped at the constructor with this message:

```text
on macOS, `EventLoop` must be created on the main thread!
```

The test process exited with code 101 before creating `App`. A separate check
of `pthread_main_np()` inside a serial test returned zero. All three watchdog
logs recorded pressure 1 and `aborted=false`.

`WindowFrame` currently clears the egui texture deltas after tessellation. The
window creates its device for a winit surface and submits both the model and
egui passes. Adding offscreen rendering to `WindowFrame` could measure the
shared owners and GPU work. Measuring the full `App` lifecycle, including
surface presentation, calls for a test entry point that owns the main thread.

The nine long scenarios await the choice of driver. The cause of the September
memory incident remains open.
