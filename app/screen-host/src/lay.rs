//! Pictures that are kept: made, laid on one another, and read.

use crate::end::{End, How};
use crate::glass::Spot;
use crate::picture::Form;
use std::sync::mpsc::channel;
use wasi_webgpu_wasmtime::reexports::wgpu_core::global::Global;
use wasi_webgpu_wasmtime::reexports::wgpu_core::id::{BufferId, DeviceId, QueueId, TextureId};
use wasi_webgpu_wasmtime::reexports::wgpu_core::{device::HostMap, resource::BufferMapOperation};
use wasi_webgpu_wasmtime::reexports::wgpu_types as wgt;

/// A picture, from its left upper corner, four bytes a pixel: red, green, blue, alpha.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    /// Its size.
    pub width: u32,
    /// Its size.
    pub height: u32,
    /// Its rows, from the top, nothing between them.
    pub bytes: Vec<u8>,
}

impl Form {
    /// A picture of this form for nobody but the host.
    pub(crate) fn make(self, global: &Global, usage: wgt::TextureUsages) -> Result<TextureId, End> {
        let about = self.texture(usage);
        let about = about.map_label_and_view_formats(|()| None, |()| vec![]);
        match global.device_create_texture(self.device, &about, None) {
            (texture, None) => Ok(texture),
            (texture, Some(error)) => {
                global.texture_drop(texture);
                let sentence = "It stopped: the GPU has no room for its picture.";
                Err(End::new(How::Stopped, sentence, error))
            }
        }
    }
}

fn whole(texture: TextureId) -> wgt::TexelCopyTextureInfo<TextureId> {
    wgt::TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: wgt::Origin3d::ZERO,
        aspect: wgt::TextureAspect::All,
    }
}

/// Copies a part of each of these to its place in `to`, one after another: the part that is as far from its left upper
/// corner as is said with it. Whether that was done: on a lost device it is not.
pub(crate) fn copy(
    global: &Global,
    (device, queue): (DeviceId, QueueId),
    parts: &[(TextureId, (u32, u32), Spot)],
    to: TextureId,
) -> bool {
    let about = wgt::CommandEncoderDescriptor { label: None };
    let (encoder, _) = global.device_create_command_encoder(device, &about, None);
    let copied = parts.iter().all(|(from, (x, y), spot)| {
        let (mut from, mut to) = (whole(*from), whole(to));
        (from.origin.x, from.origin.y) = (*x, *y);
        (to.origin.x, to.origin.y) = (spot.x, spot.y);
        let size = wgt::Extent3d {
            width: spot.width,
            height: spot.height,
            depth_or_array_layers: 1,
        };
        global
            .command_encoder_copy_texture_to_texture(encoder, &from, &to, &size)
            .is_ok()
    });
    let about = wgt::CommandBufferDescriptor { label: None };
    let (commands, wrong) = global.command_encoder_finish(encoder, &about, None);
    let sent = copied && wrong.is_none() && global.queue_submit(queue, &[commands]).is_ok();
    global.command_buffer_drop(commands);
    global.command_encoder_drop(encoder);
    sent
}

/// The pixels of a picture; none if its device is gone.
pub(crate) fn pixels(
    global: &Global,
    form: Form,
    queue: QueueId,
    texture: TextureId,
) -> Option<Pixels> {
    let line = (form.width * 4).next_multiple_of(wgt::COPY_BYTES_PER_ROW_ALIGNMENT);
    let size = u64::from(line) * u64::from(form.height);
    let about = wgt::BufferDescriptor {
        label: None,
        size,
        usage: wgt::BufferUsages::MAP_READ | wgt::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    };
    let (buffer, wrong) = global.device_create_buffer(form.device, &about, None);
    if wrong.is_some() {
        global.buffer_drop(buffer);
        return None;
    }
    let about = wgt::CommandEncoderDescriptor { label: None };
    let (encoder, _) = global.device_create_command_encoder(form.device, &about, None);
    let to = wgt::TexelCopyBufferInfo {
        buffer,
        layout: wgt::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(line),
            rows_per_image: None,
        },
    };
    let all = form.texture(wgt::TextureUsages::COPY_SRC).size;
    let copied = global.command_encoder_copy_texture_to_buffer(encoder, &whole(texture), &to, &all);
    let about = wgt::CommandBufferDescriptor { label: None };
    let (commands, wrong) = global.command_encoder_finish(encoder, &about, None);
    let sent = copied.is_ok() && wrong.is_none() && global.queue_submit(queue, &[commands]).is_ok();
    let bytes = if sent {
        mapped(global, form.device, buffer, size)
    } else {
        None
    };
    global.command_buffer_drop(commands);
    global.command_encoder_drop(encoder);
    global.buffer_drop(buffer);
    let mut bytes = bytes?;
    // Rows without the gaps between them, red first.
    let (row, line) = (form.width as usize * 4, line as usize);
    let mut all = Vec::with_capacity(row * form.height as usize);
    for padded in bytes.chunks_exact_mut(line) {
        if form.format == wgt::TextureFormat::Bgra8Unorm {
            let (pixels, _) = padded.as_chunks_mut::<4>();
            pixels.iter_mut().for_each(|pixel| pixel.swap(0, 2));
        }
        all.extend_from_slice(&padded[..row]);
    }
    Some(Pixels {
        width: form.width,
        height: form.height,
        bytes: all,
    })
}

#[allow(unsafe_code)]
fn mapped(global: &Global, device: DeviceId, buffer: BufferId, size: u64) -> Option<Vec<u8>> {
    let (tell, done) = channel();
    let map = BufferMapOperation {
        host: HostMap::Read,
        callback: Some(Box::new(move |mapped| drop(tell.send(mapped)))),
    };
    global.buffer_map_async(buffer, 0, Some(size), map).ok()?;
    let wait = wgt::PollType::wait_indefinitely();
    global.device_poll(device, wait).ok()?;
    done.recv().ok()?.ok()?;
    let (at, long) = global.buffer_get_mapped_range(buffer, 0, Some(size)).ok()?;
    // SAFETY: the buffer is mapped for reading, `long` bytes from `at`, until it is dropped, and
    // the bytes are copied here.
    let bytes = unsafe { std::slice::from_raw_parts(at.as_ptr(), long as usize) };
    Some(bytes.to_vec())
}

/// A device's queue. `wasi-webgpu-wasmtime` tells a device's number and not its queue's; the two are made
/// by one call and given back together, so they count alike. Were that to change, the GPU's library would
/// refuse the number, and the check that reads a picture would fail.
pub(crate) fn queue_of(device: DeviceId) -> QueueId {
    let (index, epoch) = device.unzip();
    QueueId::zip(index, epoch)
}
