//! Persistent shared WebGPU vertex/index buffers and pooled staging uploads.
use crate::quad::{VERTICES_PER_CELL, V_BOT_LEFT, V_BOT_RIGHT, V_TOP_LEFT, V_TOP_RIGHT};
use wgpu::util::{DeviceExt, StagingBelt};

const INDICES_PER_CELL: usize = 6;
/// Fixed staging chunk size so every chunk in the belt stays uniformly reusable.
const STAGING_CHUNK_SIZE: u64 = 512 * 1024;
const VERTEX_BUFFER_GRANULARITY: usize = 256 * 1024;
const MIN_VERTEX_BUFFER_BYTES: usize = 64 * 1024;
const SHRINK_THRESHOLD_BYTES: usize = 512 * 1024;
const SHRINK_IDLE_FRAMES: u32 = 120;
const INDEX_BUFFER_GRANULARITY_QUADS: usize = 512;

pub(crate) fn vertex_buffer_capacity(needed_bytes: usize) -> usize {
    if needed_bytes <= MIN_VERTEX_BUFFER_BYTES {
        MIN_VERTEX_BUFFER_BYTES
    } else {
        needed_bytes
            .div_ceil(VERTEX_BUFFER_GRANULARITY)
            .saturating_mul(VERTEX_BUFFER_GRANULARITY)
    }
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

pub struct WebGpuQuadBuffers {
    vertex_buffer: Option<wgpu::Buffer>,
    vertex_capacity_bytes: usize,
    index_buffer: Option<wgpu::Buffer>,
    index_capacity_quads: usize,
    staging_belt: StagingBelt,
    low_usage_frames: u32,
}

impl Default for WebGpuQuadBuffers {
    fn default() -> Self {
        Self::new()
    }
}

impl WebGpuQuadBuffers {
    pub fn new() -> Self {
        Self {
            vertex_buffer: None,
            vertex_capacity_bytes: 0,
            index_buffer: None,
            index_capacity_quads: 0,
            staging_belt: StagingBelt::new(STAGING_CHUNK_SIZE),
            low_usage_frames: 0,
        }
    }

    pub fn prepare(&mut self, device: &wgpu::Device, needed_bytes: usize, needed_quads: usize) {
        if needed_bytes > 0 {
            let need_grow =
                self.vertex_buffer.is_none() || needed_bytes > self.vertex_capacity_bytes;
            let need_shrink = !need_grow
                && should_shrink_vertex_buffer(
                    self.vertex_capacity_bytes,
                    needed_bytes,
                    &mut self.low_usage_frames,
                );
            if need_grow || need_shrink {
                let cap = vertex_buffer_capacity(needed_bytes);
                self.vertex_buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Shared Vertex Buffer"),
                    size: cap as wgpu::BufferAddress,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
                self.vertex_capacity_bytes = cap;
                self.low_usage_frames = 0;
                if need_shrink {
                    // Release excess staging chunks accumulated during peak frames.
                    self.staging_belt = StagingBelt::new(STAGING_CHUNK_SIZE);
                }
            }
        }

        if needed_quads > 0
            && (self.index_buffer.is_none() || needed_quads > self.index_capacity_quads)
        {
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
        }
    }

    pub fn upload_vertices(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        dst_offset: u64,
        data: &[u8],
    ) {
        let Some(target) = self.vertex_buffer.as_ref() else {
            return;
        };
        for (chunk_idx, chunk) in data.chunks(STAGING_CHUNK_SIZE as usize).enumerate() {
            let Some(size) = wgpu::BufferSize::new(chunk.len() as u64) else {
                continue;
            };
            let offset = dst_offset + (chunk_idx as u64) * STAGING_CHUNK_SIZE;
            let mut view = self
                .staging_belt
                .write_buffer(encoder, target, offset, size, device);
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

    pub fn vertex_buffer(&self) -> Option<&wgpu::Buffer> {
        self.vertex_buffer.as_ref()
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
        assert_eq!(vertex_buffer_capacity(1), 64 * 1024);
        assert_eq!(vertex_buffer_capacity(64 * 1024), 64 * 1024);
        assert_eq!(vertex_buffer_capacity(64 * 1024 + 1), 256 * 1024);
        // 4.1 MB grows to 4.25 MB rather than doubling to 8 MB.
        assert_eq!(
            vertex_buffer_capacity(4 * 1024 * 1024 + 100 * 1024),
            4 * 1024 * 1024 + 256 * 1024
        );

        assert_eq!(index_buffer_capacity_quads(1), 512);
        assert_eq!(index_buffer_capacity_quads(512), 512);
        assert_eq!(index_buffer_capacity_quads(513), 1024);
    }

    #[test]
    fn vertex_buffer_shrinks_only_after_sustained_low_usage() {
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
    }

    #[test]
    fn quad_indices_match_two_triangle_layout() {
        let indices = build_quad_indices(2);
        assert_eq!(indices, vec![0, 1, 2, 1, 2, 3, 4, 5, 6, 5, 6, 7]);
    }

    #[test]
    fn webgpu_staging_retires_capacity_after_idle_frames() {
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
            vb.webgpu().retire_if_idle();
        }
        assert!(vb.webgpu().vertices().capacity() >= 256 * 4);
        vb.webgpu().retire_if_idle();
        assert_eq!(vb.webgpu().vertices().capacity(), 0);
        // Can grow again after retiring.
        {
            let mut mapped = vb.map();
            mapped.extend_with(&[Vertex::default(); 4]);
        }
        assert_eq!(vb.vertex_index_count(), (4, 6));
    }

    #[test]
    fn chunked_staging_upload_roundtrips_across_multiple_chunks_and_frames() {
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

            // Exceed STAGING_CHUNK_SIZE (512 KB) to exercise multi-chunk uploads.
            let payload_len = (STAGING_CHUNK_SIZE as usize) + 64 * 1024;
            let mut buffers = WebGpuQuadBuffers::new();
            buffers.prepare(&device, payload_len, 16);

            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("readback"),
                size: payload_len as u64,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let copy_target = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("copy target"),
                size: payload_len as u64,
                usage: wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });

            for frame in 0..2u8 {
                let _ = device.poll(wgpu::PollType::Poll);
                let data: Vec<u8> = (0..payload_len)
                    .map(|i| ((i.wrapping_mul(31) ^ (i >> 8)) as u8).wrapping_add(frame))
                    .collect();
                let mut encoder = device.create_command_encoder(&Default::default());
                // Upload into copy_target via the same chunked staging path.
                for (chunk_idx, chunk) in data.chunks(STAGING_CHUNK_SIZE as usize).enumerate() {
                    let size = wgpu::BufferSize::new(chunk.len() as u64).unwrap();
                    let offset = (chunk_idx as u64) * STAGING_CHUNK_SIZE;
                    let mut view = buffers.staging_belt.write_buffer(
                        &mut encoder,
                        &copy_target,
                        offset,
                        size,
                        &device,
                    );
                    view.copy_from_slice(chunk);
                }
                // Also verify upload_vertices succeeds on the shared vertex buffer.
                buffers.upload_vertices(&device, &mut encoder, 0, &data);
                encoder.copy_buffer_to_buffer(&copy_target, 0, &readback, 0, payload_len as u64);
                buffers.finish();
                let idx = queue.submit([encoder.finish()]);
                buffers.recall();

                let (tx, rx) = std::sync::mpsc::channel();
                readback
                    .slice(..)
                    .map_async(wgpu::MapMode::Read, move |res| tx.send(res).unwrap());
                device.poll(wgpu::PollType::wait_for(idx)).unwrap();
                rx.recv().unwrap().unwrap();
                {
                    let mapped = readback.slice(..).get_mapped_range();
                    assert_eq!(&*mapped, data.as_slice(), "frame {frame} mismatch");
                }
                readback.unmap();
            }
        });
    }
}
