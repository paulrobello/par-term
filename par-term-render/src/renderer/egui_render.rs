use anyhow::Result;

use super::Renderer;

impl Renderer {
    /// Upload and free egui texture deltas, then clear them so epaint 0.36
    /// does not panic on drop.
    ///
    /// Must run even when the overlay is not drawn (occluded/lost surface,
    /// skipped pane gather). Clearing without applying drops font-atlas
    /// reallocations (`pos = None`); later frames tessellate against a new
    /// atlas while the GPU still holds the old one, which draws garbage
    /// chrome text.
    pub fn apply_egui_texture_deltas(
        &mut self,
        egui_output: &mut egui::FullOutput,
        egui_ctx: &egui::Context,
    ) {
        // Since egui 0.36 each texture id carries a SmallVec of deltas (the
        // font atlas can deliver several patches per frame), so apply them in
        // order.
        for (id, image_deltas) in &egui_output.textures_delta.set {
            for image_delta in image_deltas {
                // egui 0.34 can deliver a partial font-atlas patch before this
                // renderer has allocated the font texture — e.g. when an earlier
                // frame ran egui but skipped the GPU render, dropping the full
                // (pos = None) font upload. egui-wgpu panics on a partial update
                // of an unallocated texture (emilk/egui#8228), so pre-allocate
                // it with the complete current font atlas before applying the
                // patch.
                if image_delta.pos.is_some() && self.egui_renderer.texture(id).is_none() {
                    let full_image = egui_ctx
                        .fonts(|f| egui::epaint::ImageData::Color(std::sync::Arc::new(f.image())));
                    self.egui_renderer.update_texture(
                        self.cell_renderer.device(),
                        self.cell_renderer.queue(),
                        *id,
                        &egui::epaint::ImageDelta {
                            pos: None,
                            image: full_image,
                            options: image_delta.options,
                        },
                    );
                }
                self.egui_renderer.update_texture(
                    self.cell_renderer.device(),
                    self.cell_renderer.queue(),
                    *id,
                    image_delta,
                );
            }
        }

        for id in &egui_output.textures_delta.free {
            self.egui_renderer.free_texture(id);
        }
        // epaint 0.36 panics if a consumed delta is dropped uncleared.
        egui_output.textures_delta.clear();
    }

    /// Render egui overlay on top of the terminal
    pub(crate) fn render_egui(
        &mut self,
        surface_texture: &wgpu::SurfaceTexture,
        mut egui_output: egui::FullOutput,
        egui_ctx: &egui::Context,
        force_opaque: bool,
    ) -> Result<()> {
        use wgpu::TextureViewDescriptor;

        // Create view of the surface texture
        let view = surface_texture
            .texture
            .create_view(&TextureViewDescriptor::default());

        // Create command encoder for egui
        let mut encoder =
            self.cell_renderer
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("egui encoder"),
                });

        // Convert egui output to screen descriptor
        let screen_descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.size.width, self.size.height],
            pixels_per_point: egui_output.pixels_per_point,
        };

        self.apply_egui_texture_deltas(&mut egui_output, egui_ctx);

        // Tessellate egui shapes into paint jobs
        let mut paint_jobs = egui_ctx.tessellate(egui_output.shapes, egui_output.pixels_per_point);

        // If requested, force all egui vertices to full opacity so UI stays solid
        if force_opaque {
            for job in paint_jobs.iter_mut() {
                match &mut job.primitive {
                    egui::epaint::Primitive::Mesh(mesh) => {
                        for v in mesh.vertices.iter_mut() {
                            v.color[3] = 255;
                        }
                    }
                    egui::epaint::Primitive::Callback(_) => {}
                    // A clear rect has no vertices; opacity forcing does not apply
                    egui::epaint::Primitive::Clear(_) => {}
                }
            }
        }

        // Update egui buffers
        self.egui_renderer.update_buffers(
            self.cell_renderer.device(),
            self.cell_renderer.queue(),
            &mut encoder,
            &paint_jobs,
            &screen_descriptor,
        );

        // Render egui on top of the terminal content
        {
            let render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui render pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load, // Don't clear - render on top of terminal
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            // Convert to 'static lifetime as required by egui_renderer.render()
            let mut render_pass = render_pass.forget_lifetime();

            self.egui_renderer
                .render(&mut render_pass, &paint_jobs, &screen_descriptor);
        } // render_pass dropped here

        // Submit egui commands
        self.cell_renderer
            .queue()
            .submit(std::iter::once(encoder.finish()));

        Ok(())
    }
}
