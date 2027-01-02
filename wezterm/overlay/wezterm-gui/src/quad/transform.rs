//! Cached quads replayed with an offset, opacity and clip, and their centering adjustments.
use super::{
    BoxedQuad, HeapQuadAllocator, QuadImpl, QuadTrait, TripleLayerQuadAllocator,
    TripleLayerQuadAllocatorTrait, Vertex, IS_BG_IMAGE, IS_SOLID_COLOR, VERTICES_PER_CELL,
};
use std::convert::TryInto;

/// Streams quads directly into a backing allocator while applying translation,
/// opacity, and exact per-quad clipping without allocating an intermediate buffer.
pub struct ClippedQuadAllocator<'a> {
    dest: &'a mut dyn TripleLayerQuadAllocatorTrait,
    offset: (f32, f32),
    opacity: f32,
    clip: (f32, f32, f32, f32),
    pending: Option<(usize, BoxedQuad)>,
}

impl<'a> ClippedQuadAllocator<'a> {
    pub fn new(
        dest: &'a mut dyn TripleLayerQuadAllocatorTrait,
        offset: (f32, f32),
        opacity: f32,
        clip: (f32, f32, f32, f32),
    ) -> Self {
        Self {
            dest,
            offset,
            opacity,
            clip,
            pending: None,
        }
    }

    fn flush_pending(&mut self) {
        if let Some((layer, quad)) = self.pending.take() {
            self.emit_boxed_quad(layer, &quad);
        }
    }

    fn emit_boxed_quad(&mut self, layer: usize, quad: &BoxedQuad) {
        let (left, top, right, bottom) = quad.position;
        let (left, top, right, bottom) = (
            left + self.offset.0,
            top + self.offset.1,
            right + self.offset.0,
            bottom + self.offset.1,
        );
        let (x1, y1, x2, y2) = (
            left.max(self.clip.0),
            top.max(self.clip.1),
            right.min(self.clip.2),
            bottom.min(self.clip.3),
        );
        if !(x1 < x2 && y1 < y2) {
            return;
        }
        if self.offset == (0., 0.)
            && self.opacity == 1.
            && x1 == left
            && y1 == top
            && x2 == right
            && y2 == bottom
        {
            self.dest.extend_with(layer, &quad.to_vertices());
            return;
        }
        let mut vertices = quad.to_vertices();
        let (u1, u2, v1, v2) = quad.tex;
        let width = right - left;
        let height = bottom - top;
        let uv = |x: f32, y: f32| {
            [
                u1 + (u2 - u1) * (x - left) / width,
                v1 + (v2 - v1) * (y - top) / height,
            ]
        };
        for (vertex, (x, y)) in vertices
            .iter_mut()
            .zip([(x1, y1), (x2, y1), (x1, y2), (x2, y2)])
        {
            vertex.position = [x, y];
            vertex.tex = uv(x, y);
            vertex.fg_color[3] *= self.opacity;
            vertex.alt_color[3] *= self.opacity;
        }
        self.dest.extend_with(layer, &vertices);
    }

    pub(super) fn apply_heap(&mut self, heap: &HeapQuadAllocator) {
        self.flush_pending();
        for (layer, quads) in [(0, &heap.layer0), (1, &heap.layer1), (2, &heap.layer2)] {
            for quad in quads {
                self.emit_boxed_quad(layer, quad);
            }
        }
    }
}

impl Drop for ClippedQuadAllocator<'_> {
    fn drop(&mut self) {
        self.flush_pending();
    }
}

impl TripleLayerQuadAllocatorTrait for ClippedQuadAllocator<'_> {
    fn allocate(&mut self, layer_num: usize) -> anyhow::Result<QuadImpl<'_>> {
        self.flush_pending();
        let mut quad = BoxedQuad::default();
        quad.set_has_color(false);
        self.pending = Some((layer_num, quad));
        Ok(QuadImpl::Boxed(&mut self.pending.as_mut().unwrap().1))
    }

    fn extend_with(&mut self, layer_num: usize, vertices: &[Vertex]) {
        self.flush_pending();
        assert_eq!(vertices.len() % VERTICES_PER_CELL, 0);
        for chunk in vertices.chunks_exact(VERTICES_PER_CELL) {
            let quad = BoxedQuad::from_vertices(chunk.try_into().unwrap());
            self.emit_boxed_quad(layer_num, &quad);
        }
    }
}

impl HeapQuadAllocator {
    pub fn remove_solid_backgrounds(&mut self) {
        self.layer0.retain(|quad| quad.has_color != IS_SOLID_COLOR);
    }

    pub fn offset_glyphs_in_ranges(&mut self, ranges: &[(f32, f32)], origin_x: f32, dy: f32) {
        if ranges.is_empty() || !origin_x.is_finite() || !dy.is_finite() || dy == 0. {
            return;
        }
        for quads in [&mut self.layer0, &mut self.layer1, &mut self.layer2] {
            for quad in quads {
                if quad.has_color == IS_SOLID_COLOR || quad.has_color == IS_BG_IMAGE {
                    continue;
                }
                let center = (quad.position.0 + quad.position.2) / 2. - origin_x;
                // Nested button and drag-target surfaces can overlap the same glyph.
                if ranges
                    .iter()
                    .any(|(left, right)| center >= *left && center < *right)
                {
                    quad.position.1 += dy;
                    quad.position.3 += dy;
                }
            }
        }
    }

    pub fn apply_transformed(
        &self,
        other: &mut TripleLayerQuadAllocator,
        offset: (f32, f32),
        opacity: f32,
        clip: (f32, f32, f32, f32),
    ) {
        let mut clipped = ClippedQuadAllocator::new(other, offset, opacity, clip);
        clipped.apply_heap(self);
    }
}

#[cfg(test)]
mod dot_term_tests {
    use super::super::{
        ClippedQuadAllocator, HeapQuadAllocator, QuadTrait, TripleLayerQuadAllocator,
        TripleLayerQuadAllocatorTrait,
    };
    use ::window::color::LinearRgba;

    #[test]
    fn heap_quad_allocator_copies_contiguous_quads_and_shrinks() {
        let mut src = HeapQuadAllocator::default();
        for layer in 0..3 {
            let mut quad = src.allocate(layer).unwrap();
            quad.set_position(1.0 + layer as f32, 2.0, 10.0, 20.0);
            quad.set_texture_discrete(0.1, 0.2, 0.3, 0.4);
            quad.set_fg_color(LinearRgba::with_components(0.25, 0.5, 0.75, 1.0));
        }
        src.shrink_to_fit();
        assert_eq!(src.layer0.capacity(), 1);
        assert_eq!(src.layer1.capacity(), 1);
        assert_eq!(src.layer2.capacity(), 1);

        let mut dst = HeapQuadAllocator::default();
        src.apply_to(&mut TripleLayerQuadAllocator::Heap(&mut dst))
            .unwrap();
        assert_eq!(dst.layer0.len(), 1);
        assert_eq!(dst.layer1.len(), 1);
        assert_eq!(dst.layer2.len(), 1);
        assert_eq!(dst.layer0[0].position, (1.0, 2.0, 10.0, 20.0));
        assert_eq!(dst.layer1[0].position, (2.0, 2.0, 10.0, 20.0));
        assert_eq!(dst.layer2[0].position, (3.0, 2.0, 10.0, 20.0));
        assert_eq!(dst.layer1[0].tex, (0.1, 0.2, 0.3, 0.4));

        // Vertex slice roundtrip through extend_with preserves quad geometry.
        let verts = dst.layer1[0].to_vertices();
        dst.extend_with(1, &verts);
        assert_eq!(dst.layer1.len(), 2);
        assert_eq!(dst.layer1[1].position, (2.0, 2.0, 10.0, 20.0));
        assert_eq!(dst.layer1[1].tex, (0.1, 0.2, 0.3, 0.4));
    }

    #[test]
    fn clipped_quad_allocator_clips_overflowing_glyphs_and_matches_apply_transformed() {
        let mut src = HeapQuadAllocator::default();

        // 1. Fully contained quad (hits fast path when stationary).
        {
            let mut q = src.allocate(1).unwrap();
            q.set_position(10., 20., 30., 40.);
            q.set_texture_discrete(0., 1., 0., 1.);
            q.set_fg_color(LinearRgba::with_components(1., 1., 1., 0.8));
            q.set_hsv(None);
        }
        // 2. Double-height line on last row overflowing bottom clip boundary.
        {
            let mut q = src.allocate(1).unwrap();
            q.set_position(10., 90., 30., 110.);
            q.set_texture_discrete(0., 1., 0., 1.);
            q.set_fg_color(LinearRgba::with_components(1., 1., 1., 1.));
            q.set_hsv(None);
        }
        // 3. Negative-bearing glyph overflowing left clip boundary.
        {
            let mut q = src.allocate(1).unwrap();
            q.set_position(-5., 20., 15., 40.);
            q.set_texture_discrete(0., 1., 0., 1.);
            q.set_fg_color(LinearRgba::with_components(1., 1., 1., 1.));
            q.set_hsv(None);
        }
        // 4. Completely outside clip boundary (must be culled).
        {
            let mut q = src.allocate(1).unwrap();
            q.set_position(105., 20., 120., 40.);
            q.set_texture_discrete(0., 1., 0., 1.);
            q.set_fg_color(LinearRgba::with_components(1., 1., 1., 1.));
            q.set_hsv(None);
        }

        let clip = (0., 0., 100., 100.);

        // Stationary (offset = 0, opacity = 1): overflowing quads must still be clipped!
        let mut streamed = HeapQuadAllocator::default();
        {
            let mut clipped = TripleLayerQuadAllocator::Clipped(ClippedQuadAllocator::new(
                &mut streamed,
                (0., 0.),
                1.,
                clip,
            ));
            src.apply_to(&mut clipped).unwrap();
            // Also test direct allocate() flushed on Drop.
            let mut direct = clipped.allocate(2).unwrap();
            direct.set_position(90., 90., 110., 110.);
            direct.set_texture_discrete(0., 1., 0., 1.);
            direct.set_fg_color(LinearRgba::with_components(1., 1., 1., 1.));
            direct.set_hsv(None);
        }

        assert_eq!(streamed.layer1.len(), 3, "outside quad must be culled");
        assert_eq!(streamed.layer1[0].position, (10., 20., 30., 40.));
        assert_eq!(streamed.layer1[0].tex, (0., 1., 0., 1.));

        // Double-height overflow clipped at y = 100 with half-V UV interpolation.
        assert_eq!(streamed.layer1[1].position, (10., 90., 30., 100.));
        assert_eq!(streamed.layer1[1].tex, (0., 1., 0., 0.5));

        // Negative bearing clipped at x = 0 with U = 0.25..1.0.
        assert_eq!(streamed.layer1[2].position, (0., 20., 15., 40.));
        assert_eq!(streamed.layer1[2].tex, (0.25, 1., 0., 1.));

        // Direct allocate() quad flushed on drop and clipped on both axes.
        assert_eq!(streamed.layer2.len(), 1);
        assert_eq!(streamed.layer2[0].position, (90., 90., 100., 100.));
        assert_eq!(streamed.layer2[0].tex, (0., 0.5, 0., 0.5));

        // Moving (non-zero offset + partial opacity) matches apply_transformed identically.
        let mut via_clipped = HeapQuadAllocator::default();
        {
            let mut clipped = TripleLayerQuadAllocator::Clipped(ClippedQuadAllocator::new(
                &mut via_clipped,
                (5., -10.),
                0.5,
                clip,
            ));
            src.apply_to(&mut clipped).unwrap();
        }
        let mut via_apply = HeapQuadAllocator::default();
        src.apply_transformed(
            &mut TripleLayerQuadAllocator::Heap(&mut via_apply),
            (5., -10.),
            0.5,
            clip,
        );
        assert_eq!(via_clipped.layer1.len(), via_apply.layer1.len());
        for (a, b) in via_clipped.layer1.iter().zip(via_apply.layer1.iter()) {
            assert_eq!(a.position, b.position);
            assert_eq!(a.tex, b.tex);
            assert_eq!(a.fg_color, b.fg_color);
            assert_eq!(a.alt_color, b.alt_color);
        }
    }
}
