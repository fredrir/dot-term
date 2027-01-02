//! Persistent shared WebGPU vertex/index buffers and pooled staging uploads.
use crate::quad::{Vertex, VERTICES_PER_CELL, V_BOT_LEFT, V_BOT_RIGHT, V_TOP_LEFT, V_TOP_RIGHT};
use wgpu::util::{DeviceExt, StagingBelt};

const INDICES_PER_CELL: usize = 6;
const QUAD_BYTES: usize = VERTICES_PER_CELL * std::mem::size_of::<Vertex>();
/// Fixed staging chunk size so every chunk in the belt stays uniformly reusable.
const STAGING_CHUNK_SIZE: u64 = 512 * 1024;
const VERTEX_BUFFER_GRANULARITY: usize = 256 * 1024;
const MIN_VERTEX_BUFFER_BYTES: usize = 64 * 1024;
const SHRINK_THRESHOLD_BYTES: usize = 512 * 1024;
const SHRINK_IDLE_FRAMES: u32 = 120;
const INDEX_BUFFER_GRANULARITY_QUADS: usize = 512;
const INDEX_SHRINK_THRESHOLD_QUADS: usize = 16_384;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct VertexSlicePlan {
    pub(crate) batch_index: usize,
    pub(crate) buffer_index: usize,
    pub(crate) byte_offset: u64,
    pub(crate) byte_len: u64,
    pub(crate) src_byte_offset: usize,
    pub(crate) quad_count: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct VertexBatchLayout {
    pub(crate) slices: Vec<VertexSlicePlan>,
    pub(crate) slot_bytes: Vec<usize>,
    pub(crate) max_quads: usize,
}

/// Partition per-sublayer vertex byte lengths into one or more GPU vertex buffer
/// slots so no individual buffer ever exceeds `max_buffer_size`.
pub(crate) fn plan_vertex_batches(
    batch_byte_lens: &[usize],
    max_buffer_size: usize,
) -> VertexBatchLayout {
    let max_quad_bytes = (max_buffer_size / QUAD_BYTES) * QUAD_BYTES;
    assert!(
        max_quad_bytes >= QUAD_BYTES,
        "max_buffer_size ({}) smaller than a single quad ({})",
        max_buffer_size,
        QUAD_BYTES
    );

    let mut slices = Vec::with_capacity(batch_byte_lens.len());
    let mut slot_bytes: Vec<usize> = Vec::new();
    let mut max_quads = 0usize;

    for (batch_index, &batch_len) in batch_byte_lens.iter().enumerate() {
        debug_assert_eq!(batch_len % QUAD_BYTES, 0);
        let mut remaining = batch_len;
        let mut src_byte_offset = 0usize;

        while remaining > 0 {
            let need_new_slot = match slot_bytes.last().copied() {
                None => true,
                Some(used) => {
                    used >= max_quad_bytes
                        || (used > 0
                            && remaining <= max_quad_bytes
                            && used + remaining > max_quad_bytes)
                }
            };
            if need_new_slot {
                slot_bytes.push(0);
            }

            let buffer_index = slot_bytes.len() - 1;
            let byte_offset = slot_bytes[buffer_index];
            let avail = max_quad_bytes - byte_offset;
            let take = remaining.min(avail);
            let quad_count = take / QUAD_BYTES;

            slices.push(VertexSlicePlan {
                batch_index,
                buffer_index,
                byte_offset: byte_offset as u64,
                byte_len: take as u64,
                src_byte_offset,
                quad_count,
            });
            slot_bytes[buffer_index] += take;
            max_quads = max_quads.max(quad_count);
            src_byte_offset += take;
            remaining -= take;
        }
    }

    VertexBatchLayout {
        slices,
        slot_bytes,
        max_quads,
    }
}

pub(crate) fn vertex_buffer_capacity(needed_bytes: usize, max_buffer_size: usize) -> usize {
    let max_aligned = max_buffer_size & !3;
    let rounded = if needed_bytes <= MIN_VERTEX_BUFFER_BYTES {
        MIN_VERTEX_BUFFER_BYTES
    } else {
        needed_bytes
            .div_ceil(VERTEX_BUFFER_GRANULARITY)
            .saturating_mul(VERTEX_BUFFER_GRANULARITY)
    };
    rounded.min(max_aligned).max(needed_bytes)
}

pub(crate) fn index_buffer_capacity_quads(needed_quads: usize) -> usize {
    needed_quads
        .max(1)
        .div_ceil(INDEX_BUFFER_GRANULARITY_QUADS)
        .saturating_mul(INDEX_BUFFER_GRANULARITY_QUADS)
}

pub(crate) fn should_shrink_vertex_buffer(
    capacity_bytes: usize,
    needed_bytes: usize,
    low_usage_frames: &mut u32,
) -> bool {
    if capacity_bytes > SHRINK_THRESHOLD_BYTES && needed_bytes.saturating_mul(2) <= capacity_bytes {
        *low_usage_frames += 1;
        if *low_usage_frames >= SHRINK_IDLE_FRAMES {
            *low_usage_frames = 0;
            return true;
        }
    } else {
        *low_usage_frames = 0;
    }
    false
}

pub(crate) fn should_shrink_index_buffer(
    capacity_quads: usize,
    needed_quads: usize,
    low_usage_frames: &mut u32,
) -> bool {
    if capacity_quads > INDEX_SHRINK_THRESHOLD_QUADS
        && needed_quads.saturating_mul(4) <= capacity_quads
    {
        *low_usage_frames += 1;
        if *low_usage_frames >= SHRINK_IDLE_FRAMES {
            *low_usage_frames = 0;
            return true;
        }
    } else {
        *low_usage_frames = 0;
    }
    false
}

fn build_quad_indices(num_quads: usize) -> Vec<u32> {
    let mut indices = Vec::with_capacity(num_quads * INDICES_PER_CELL);
    for q in 0..num_quads {
        let idx = (q * VERTICES_PER_CELL) as u32;
        indices.push(idx + V_TOP_LEFT as u32);
        indices.push(idx + V_TOP_RIGHT as u32);
        indices.push(idx + V_BOT_LEFT as u32);
        indices.push(idx + V_TOP_RIGHT as u32);
        indices.push(idx + V_BOT_LEFT as u32);
        indices.push(idx + V_BOT_RIGHT as u32);
    }
    indices
}

struct VertexBufferSlot {
    buffer: wgpu::Buffer,
    capacity_bytes: usize,
    low_usage_frames: u32,
}

pub struct WebGpuQuadBuffers {
    vertex_buffers: Vec<VertexBufferSlot>,
    index_buffer: Option<wgpu::Buffer>,
    index_capacity_quads: usize,
    index_low_usage_frames: u32,
    staging_belt: StagingBelt,
    #[cfg(test)]
    vertex_usage: wgpu::BufferUsages,
}

impl Default for WebGpuQuadBuffers {
    fn default() -> Self {
        Self::new()
    }
}

impl WebGpuQuadBuffers {
    pub fn new() -> Self {
        Self {
            vertex_buffers: Vec::new(),
            index_buffer: None,
            index_capacity_quads: 0,
            index_low_usage_frames: 0,
            staging_belt: StagingBelt::new(STAGING_CHUNK_SIZE),
            #[cfg(test)]
            vertex_usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_with_readback() -> Self {
        Self {
            vertex_usage: wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            ..Self::new()
        }
    }

    fn vertex_buffer_usage(&self) -> wgpu::BufferUsages {
        #[cfg(test)]
        {
            self.vertex_usage
        }
        #[cfg(not(test))]
        {
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST
        }
    }

    fn create_vertex_buffer(&self, device: &wgpu::Device, capacity_bytes: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Shared Vertex Buffer"),
            size: capacity_bytes as wgpu::BufferAddress,
            usage: self.vertex_buffer_usage(),
            mapped_at_creation: false,
        })
    }

    pub fn prepare(&mut self, device: &wgpu::Device, slot_bytes: &[usize], needed_quads: usize) {
        let max_buffer_size = device.limits().max_buffer_size as usize;
        let mut reset_belt = false;

        for (idx, &needed_bytes) in slot_bytes.iter().enumerate() {
            if needed_bytes == 0 {
                continue;
            }
            if idx == self.vertex_buffers.len() {
                let cap = vertex_buffer_capacity(needed_bytes, max_buffer_size);
                self.vertex_buffers.push(VertexBufferSlot {
                    buffer: self.create_vertex_buffer(device, cap),
                    capacity_bytes: cap,
                    low_usage_frames: 0,
                });
                continue;
            }
            let slot = &mut self.vertex_buffers[idx];
            let need_grow = needed_bytes > slot.capacity_bytes;
            let need_shrink = !need_grow
                && should_shrink_vertex_buffer(
                    slot.capacity_bytes,
                    needed_bytes,
                    &mut slot.low_usage_frames,
                );
            if need_grow || need_shrink {
                let cap = vertex_buffer_capacity(needed_bytes, max_buffer_size);
                let buffer = self.create_vertex_buffer(device, cap);
                let slot = &mut self.vertex_buffers[idx];
                slot.buffer = buffer;
                slot.capacity_bytes = cap;
                slot.low_usage_frames = 0;
                if need_shrink {
                    reset_belt = true;
                }
            }
        }

        let mut keep_len = self.vertex_buffers.len();
        for idx in (slot_bytes.len()..self.vertex_buffers.len()).rev() {
            let slot = &mut self.vertex_buffers[idx];
            slot.low_usage_frames = slot.low_usage_frames.saturating_add(1);
            if idx + 1 == keep_len && slot.low_usage_frames >= SHRINK_IDLE_FRAMES {
                keep_len = idx;
                reset_belt = true;
            }
        }
        if keep_len < self.vertex_buffers.len() {
            self.vertex_buffers.truncate(keep_len);
        }
        if reset_belt {
            // Release excess staging chunks accumulated during peak frames.
            self.staging_belt = StagingBelt::new(STAGING_CHUNK_SIZE);
        }

        if needed_quads > 0 {
            let need_grow = self.index_buffer.is_none() || needed_quads > self.index_capacity_quads;
            let need_shrink = !need_grow
                && should_shrink_index_buffer(
                    self.index_capacity_quads,
                    needed_quads,
                    &mut self.index_low_usage_frames,
                );
            if need_grow || need_shrink {
                let cap = index_buffer_capacity_quads(needed_quads);
                let indices = build_quad_indices(cap);
                self.index_buffer = Some(device.create_buffer_init(
                    &wgpu::util::BufferInitDescriptor {
                        label: Some("Shared Index Buffer"),
                        usage: wgpu::BufferUsages::INDEX,
                        contents: bytemuck::cast_slice(&indices),
                    },
                ));
                self.index_capacity_quads = cap;
                self.index_low_usage_frames = 0;
            }
        }
    }

    pub fn upload_vertices(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        buffer_index: usize,
        dst_offset: u64,
        data: &[u8],
    ) {
        let Some(slot) = self.vertex_buffers.get(buffer_index) else {
            return;
        };
        for (chunk_idx, chunk) in data.chunks(STAGING_CHUNK_SIZE as usize).enumerate() {
            let Some(size) = wgpu::BufferSize::new(chunk.len() as u64) else {
                continue;
            };
            let offset = dst_offset + (chunk_idx as u64) * STAGING_CHUNK_SIZE;
            let mut view =
                self.staging_belt
                    .write_buffer(encoder, &slot.buffer, offset, size, device);
            view.copy_from_slice(chunk);
        }
    }

    pub fn upload_uniform(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::Buffer,
        data: &[u8],
    ) {
        let Some(size) = wgpu::BufferSize::new(data.len() as u64) else {
            return;
        };
        let mut view = self
            .staging_belt
            .write_buffer(encoder, target, 0, size, device);
        view.copy_from_slice(data);
    }

    pub fn finish(&mut self) {
        self.staging_belt.finish();
    }

    pub fn recall(&mut self) {
        self.staging_belt.recall();
    }

    pub fn vertex_buffer(&self, buffer_index: usize) -> Option<&wgpu::Buffer> {
        self.vertex_buffers.get(buffer_index).map(|s| &s.buffer)
    }

    pub fn index_buffer(&self) -> Option<&wgpu::Buffer> {
        self.index_buffer.as_ref()
    }
}

#[cfg(test)]
mod dot_term_tests {
    use super::*;

    #[test]
    fn vertex_and_index_buffer_capacities_round_without_power_of_two_bloat() {
        let limit = 256 * 1024 * 1024;
        assert_eq!(vertex_buffer_capacity(1, limit), 64 * 1024);
        assert_eq!(vertex_buffer_capacity(64 * 1024, limit), 64 * 1024);
        assert_eq!(vertex_buffer_capacity(64 * 1024 + 1, limit), 256 * 1024);
        // 4.1 MB grows to 4.25 MB rather than doubling to 8 MB.
        assert_eq!(
            vertex_buffer_capacity(4 * 1024 * 1024 + 100 * 1024, limit),
            4 * 1024 * 1024 + 256 * 1024
        );
        // Rounding never exceeds max_buffer_size.
        let tight_limit = 100 * 1024 * 1024 + 128;
        assert_eq!(
            vertex_buffer_capacity(tight_limit - 16, tight_limit),
            tight_limit
        );

        assert_eq!(index_buffer_capacity_quads(1), 512);
        assert_eq!(index_buffer_capacity_quads(512), 512);
        assert_eq!(index_buffer_capacity_quads(513), 1024);
    }

    #[test]
    fn vertex_batches_partition_across_buffers_within_max_buffer_size() {
        let max_buf = 268_435_456usize; // 256 MiB Metal limit
        let half_million_quads = 500_000 * QUAD_BYTES; // 136_000_000 bytes
        let layout = plan_vertex_batches(&[half_million_quads, half_million_quads], max_buf);
        assert_eq!(
            layout.slot_bytes,
            vec![half_million_quads, half_million_quads]
        );
        assert_eq!(layout.slices.len(), 2);
        assert_eq!(layout.slices[0].buffer_index, 0);
        assert_eq!(layout.slices[0].byte_offset, 0);
        assert_eq!(layout.slices[1].buffer_index, 1);
        assert_eq!(layout.slices[1].byte_offset, 0);
        assert_eq!(layout.max_quads, 500_000);
        for &slot in &layout.slot_bytes {
            assert!(vertex_buffer_capacity(slot, max_buf) <= max_buf);
        }

        // Small batches still pack into a single shared vertex buffer.
        let packed = plan_vertex_batches(&[10 * QUAD_BYTES, 20 * QUAD_BYTES], max_buf);
        assert_eq!(packed.slot_bytes, vec![30 * QUAD_BYTES]);
        assert_eq!(packed.slices[0].buffer_index, 0);
        assert_eq!(packed.slices[1].buffer_index, 0);
        assert_eq!(packed.slices[1].byte_offset, (10 * QUAD_BYTES) as u64);

        // Even a single batch exceeding max_buffer_size splits cleanly on quad boundaries.
        let tiny_limit = 10 * QUAD_BYTES + 100;
        let split = plan_vertex_batches(&[23 * QUAD_BYTES], tiny_limit);
        assert_eq!(
            split.slot_bytes,
            vec![10 * QUAD_BYTES, 10 * QUAD_BYTES, 3 * QUAD_BYTES]
        );
        assert_eq!(split.slices.len(), 3);
        assert_eq!(split.slices[0].src_byte_offset, 0);
        assert_eq!(split.slices[1].src_byte_offset, 10 * QUAD_BYTES);
        assert_eq!(split.slices[2].src_byte_offset, 20 * QUAD_BYTES);
        assert_eq!(split.max_quads, 10);
    }

    #[test]
    fn vertex_and_index_buffers_shrink_only_after_sustained_low_usage() {
        let cap = 4 * 1024 * 1024;
        let low = 1024 * 1024;
        let mut frames = 0;

        // Occasional high-usage frame resets the shrink hysteresis counter.
        for _ in 0..100 {
            assert!(!should_shrink_vertex_buffer(cap, low, &mut frames));
        }
        assert!(!should_shrink_vertex_buffer(
            cap,
            3 * 1024 * 1024,
            &mut frames
        ));
        assert_eq!(frames, 0);

        for _ in 0..(SHRINK_IDLE_FRAMES - 1) {
            assert!(!should_shrink_vertex_buffer(cap, low, &mut frames));
        }
        assert!(should_shrink_vertex_buffer(cap, low, &mut frames));
        assert_eq!(frames, 0);

        // Buffers at or below threshold never churn by shrinking.
        for _ in 0..(SHRINK_IDLE_FRAMES * 2) {
            assert!(!should_shrink_vertex_buffer(
                SHRINK_THRESHOLD_BYTES,
                1024,
                &mut frames
            ));
        }

        // Index buffer shrinks after sustained low utilization when above threshold.
        let mut idx_frames = 0;
        let big_index_cap = 100_000;
        for _ in 0..(SHRINK_IDLE_FRAMES - 1) {
            assert!(!should_shrink_index_buffer(
                big_index_cap,
                512,
                &mut idx_frames
            ));
        }
        assert!(should_shrink_index_buffer(
            big_index_cap,
            512,
            &mut idx_frames
        ));
        assert_eq!(idx_frames, 0);
        for _ in 0..(SHRINK_IDLE_FRAMES * 2) {
            assert!(!should_shrink_index_buffer(
                INDEX_SHRINK_THRESHOLD_QUADS,
                512,
                &mut idx_frames
            ));
        }
    }

    #[test]
    fn quad_indices_match_two_triangle_layout() {
        let indices = build_quad_indices(2);
        assert_eq!(indices, vec![0, 1, 2, 1, 2, 3, 4, 5, 6, 5, 6, 7]);
    }

    #[test]
    fn webgpu_staging_shrinks_idle_and_underutilized_active_layers() {
        use crate::quad::{QuadAllocator, Vertex};
        use crate::renderstate::{TripleVertexBuffer, WebGpuQuadStaging};

        let vb = TripleVertexBuffer::WebGpu(WebGpuQuadStaging::new());
        {
            let mut mapped = vb.map();
            for _ in 0..256 {
                let _ = mapped.allocate().unwrap();
            }
        }
        assert_eq!(vb.vertex_index_count(), (256 * 4, 256 * 6));
        assert!(vb.webgpu().vertices().capacity() >= 256 * 4);

        vb.clear_quad_allocation();
        assert_eq!(vb.vertex_index_count(), (0, 0));
        // Still keeps capacity across transient empty frames before the idle threshold.
        for _ in 0..59 {
            vb.webgpu().maybe_shrink();
        }
        assert!(vb.webgpu().vertices().capacity() >= 256 * 4);
        vb.webgpu().maybe_shrink();
        assert_eq!(vb.webgpu().vertices().capacity(), 0);

        // Active layer spiking to 100k quads then returning to 1 quad shrinks after sustained low usage.
        {
            let mut mapped = vb.map();
            for _ in 0..100_000 {
                let _ = mapped.allocate().unwrap();
            }
        }
        let peak_cap = vb.webgpu().vertices().capacity();
        assert!(peak_cap >= 400_000);
        for _ in 0..120 {
            vb.clear_quad_allocation();
            vb.map().extend_with(&[Vertex::default(); 4]);
            vb.webgpu().maybe_shrink();
        }
        let shrunk_cap = vb.webgpu().vertices().capacity();
        assert!(
            shrunk_cap < peak_cap / 16,
            "active staging vector should shrink from peak {}, still {}",
            peak_cap,
            shrunk_cap
        );
        assert_eq!(vb.vertex_index_count(), (4, 6));
    }

    #[test]
    fn chunked_staging_upload_roundtrips_production_vertex_buffers_and_respects_device_limit() {
        smol::block_on(async {
            let instance = wgpu::Instance::default();
            let Ok(adapter) = instance
                .request_adapter(&wgpu::RequestAdapterOptions::default())
                .await
            else {
                eprintln!("No headless GPU adapter; skipping WebGpuQuadBuffers GPU test");
                return;
            };
            let (device, queue) = adapter
                .request_device(&wgpu::DeviceDescriptor::default())
                .await
                .unwrap();

            // Exceed STAGING_CHUNK_SIZE (512 KB) across two offsets in slot 0 and a second slot.
            let slice_len = QUAD_BYTES * 2200; // ~598 KB (> 512 KB chunk size)
            let slot0_len = slice_len * 2;
            let slot1_len = QUAD_BYTES * 64;
            let mut buffers = WebGpuQuadBuffers::new_with_readback();
            buffers.prepare(&device, &[slot0_len, slot1_len], 2200);

            let readback0 = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback0"),
                size: slot0_len as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let readback1 = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback1"),
                size: slot1_len as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });

            for frame in 0..3u8 {
                let _ = device.poll(wgpu::PollType::Poll);
                let data0: Vec<u8> = (0..slot0_len)
                    .map(|i| ((i.wrapping_mul(31) ^ (i >> 8)) as u8).wrapping_add(frame))
                    .collect();
                let data1: Vec<u8> = (0..slot1_len)
                    .map(|i| ((i.wrapping_mul(17) ^ 0x5A) as u8).wrapping_add(frame))
                    .collect();
                let mut encoder = device.create_command_encoder(&Default::default());
                // Exercise production upload_vertices at zero and non-zero offsets and multiple slots.
                buffers.upload_vertices(&device, &mut encoder, 0, 0, &data0[..slice_len]);
                buffers.upload_vertices(
                    &device,
                    &mut encoder,
                    0,
                    slice_len as u64,
                    &data0[slice_len..],
                );
                buffers.upload_vertices(&device, &mut encoder, 1, 0, &data1);
                // Read back directly from the production vertex buffers written by upload_vertices.
                encoder.copy_buffer_to_buffer(
                    buffers.vertex_buffer(0).unwrap(),
                    0,
                    &readback0,
                    0,
                    slot0_len as u64,
                );
                encoder.copy_buffer_to_buffer(
                    buffers.vertex_buffer(1).unwrap(),
                    0,
                    &readback1,
                    0,
                    slot1_len as u64,
                );
                buffers.finish();
                let idx = queue.submit([encoder.finish()]);
                buffers.recall();

                for (rb, expected, label) in [
                    (&readback0, data0.as_slice(), "slot0"),
                    (&readback1, data1.as_slice(), "slot1"),
                ] {
                    let (tx, rx) = std::sync::mpsc::channel();
                    rb.slice(..)
                        .map_async(wgpu::MapMode::Read, move |res| tx.send(res).unwrap());
                    device.poll(wgpu::PollType::wait_for(idx.clone())).unwrap();
                    rx.recv().unwrap().unwrap();
                    {
                        let mapped = rb.slice(..).get_mapped_range();
                        assert_eq!(&*mapped, expected, "frame {frame} {label} mismatch");
                    }
                    rb.unmap();
                }
            }

            // Two individually valid layers whose aggregate exceeds max_buffer_size partition
            // across separate vertex buffers with zero WebGPU validation errors.
            let max_buf = device.limits().max_buffer_size as usize;
            let large_layer = ((max_buf / 2 + 1024 * 1024) / QUAD_BYTES) * QUAD_BYTES;
            if large_layer <= max_buf && large_layer * 2 > max_buf {
                let layout = plan_vertex_batches(&[large_layer, large_layer], max_buf);
                assert_eq!(layout.slot_bytes.len(), 2);
                device.push_error_scope(wgpu::ErrorFilter::Validation);
                let mut large_buffers = WebGpuQuadBuffers::new();
                large_buffers.prepare(&device, &layout.slot_bytes, 16);
                let err = device.pop_error_scope().await;
                assert!(
                    err.is_none(),
                    "partitioned prepare should not trigger validation error: {:?}",
                    err
                );
                assert!(large_buffers.vertex_buffer(0).is_some());
                assert!(large_buffers.vertex_buffer(1).is_some());

                // Returning to a single small slot retires the extra buffer after idle frames.
                for _ in 0..SHRINK_IDLE_FRAMES {
                    large_buffers.prepare(&device, &[QUAD_BYTES * 8], 8);
                }
                assert!(large_buffers.vertex_buffer(0).is_some());
                assert!(large_buffers.vertex_buffer(1).is_none());
            }
        });
    }
}
