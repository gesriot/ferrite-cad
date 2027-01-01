// SPDX-License-Identifier: MIT
use super::*;
use crate::graphics::Images;
use ferritecad_viewport_gpu::SurfaceOutcome as Outcome;

fn pixels(l: &mut Lesson) -> Vec<u8> {
    let frame = l.draw_frame(SIZE);
    let bytes = u64::from(SIZE.0 * SIZE.1 * 4);
    let device = l.renderer.device();
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        frame.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buf,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIZE.0 * 4),
                rows_per_image: None,
            },
        },
        frame.size(),
    );
    l.renderer.queue().submit([encoder.finish()]);
    buf.slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.expect("copy"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("frame complete");
    buf.slice(..).get_mapped_range().expect("pixels").to_vec()
}

fn device(instance: &wgpu::Instance, l: &mut Lesson, images: &Images) {
    let info = l.renderer.adapter().get_info();
    let adapter = Renderer::adapters(instance)
        .into_iter()
        .find(|a| a.get_info() == info)
        .expect("fresh handle to the same adapter");
    let next = Renderer::for_window(adapter, || {}).expect("open device");
    l.interface = images.upload(&next, capture::FORMAT).expect("replay atlas");
    l.renderer = next;
}

fn exercise(l: &mut Lesson, name: &str, count: usize) {
    let mut images = Images::default();
    images.remember(&l.output.textures_delta);
    let before = pixels(l);
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    device(&instance, l, &images);
    let camera = *l.frame.window.input.camera();
    let dragging = l.frame.window.input.is_dragging();
    let tabs = l.frame.window.tabs.order().to_vec();
    let undo = l.frame.window.sessions.can_undo();
    let selected = l.frame.window.scene.selection.marked();
    for (outcome, expected) in [
        (Outcome::Optimal(()), Ok(Some(((), false)))),
        (Outcome::Suboptimal(()), Ok(Some(((), true)))),
        (Outcome::Validation, Err(Outcome::Validation)),
        (Outcome::Lost, Err(Outcome::Lost)),
        (Outcome::Outdated, Err(Outcome::Outdated)),
        (Outcome::Timeout, Ok(None)),
        (Outcome::Occluded, Ok(None)),
    ] {
        let action = outcome.acquire();
        assert_eq!(action, expected);
        if action.is_err() {
            l.interface = images
                .upload(&l.renderer, capture::FORMAT)
                .expect("restore interface");
        }
        assert!(pixels(l) == before, "{name}: {outcome:?}");
    }
    let mut resident = None;
    for i in 1..=count {
        l.renderer.device().destroy();
        let _ = l
            .renderer
            .device()
            .poll(wgpu::PollType::wait_indefinitely());
        assert!(
            l.renderer
                .check_device()
                .expect_err("device gone")
                .to_string()
                .contains("Destroyed")
        );
        device(&instance, l, &images);
        assert!(pixels(l) == before, "{name}: loss {i}");
        let report = instance.generate_report().expect("native memory counters");
        let hub = report.hub_report();
        assert_eq!(hub.devices.num_kept_from_user, 1);
        assert_eq!(hub.queues.num_kept_from_user, 1);
        let counts = (
            hub.buffers.num_kept_from_user,
            hub.textures.num_kept_from_user,
            hub.texture_views.num_kept_from_user,
            hub.render_pipelines.num_kept_from_user,
        );
        assert_eq!(
            *resident.get_or_insert(counts),
            counts,
            "resources grew on loss {i}"
        );
        eprintln!(
            "{name} loss {i}: {} buffers, {} textures",
            hub.buffers.num_kept_from_user, hub.textures.num_kept_from_user
        );
        assert_eq!(*l.frame.window.input.camera(), camera);
        assert_eq!(l.frame.window.input.is_dragging(), dragging);
        assert_eq!(l.frame.window.tabs.order(), tabs);
        assert_eq!(l.frame.window.sessions.can_undo(), undo);
        assert_eq!(l.frame.window.scene.selection.marked(), selected);
    }
    l.capture(name);
}

fn plate_lesson() -> Option<Lesson> {
    let mut l = Lesson::new()?;
    l.settle();
    l.step("plate", "Click **Plate**");
    l.settle();
    Some(l)
}

#[test]
fn graphics_recovery_replays_the_same_frame_when_idle_editing_dragging_and_tabbed() {
    let Some(mut idle) = plate_lesson() else {
        return;
    };
    exercise(&mut idle, "idle", 1);
    drop(idle);

    let mut form = on_plate("Choose **Boss…**").expect("plate with a form");
    assert!(crate::form_open(&form.frame.window.creates.sketch));
    exercise(&mut form, "form", 1);
    drop(form);

    let mut drag = plate_lesson().expect("plate");
    let input = &mut drag.frame.window.input;
    input.handle(ViewportEvent::PointerMoved { x: 800., y: 400. }, false);
    input.handle(
        ViewportEvent::PointerPressed(crate::PointerButton::Primary),
        false,
    );
    input.handle(ViewportEvent::PointerMoved { x: 900., y: 430. }, false);
    assert!(input.is_dragging());
    exercise(&mut drag, "drag", 1);
    drop(drag);

    let mut tabs = plate_lesson().expect("plate");
    let path = tabs.files.path().join("other.fcad");
    crate::sessions::tests::tabs::plate(&path, 12.);
    let w = &mut tabs.frame.window;
    let (scene, session) =
        sessions::open_for_view(w.private.path(), &path, &OperationContext::default())
            .expect("second document");
    let path = session.current().path().to_owned();
    tabs.frame.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(session)));
    tabs.settle();
    assert_eq!(tabs.frame.window.tabs.count(), 2);
    exercise(&mut tabs, "tabs", 1);
}

#[test]
#[ignore = "repeated physical device loss under the memory guard"]
fn graphics_recovery_fifty_losses() {
    let Some(mut l) = plate_lesson() else { return };
    exercise(&mut l, "fifty", 50);
}
