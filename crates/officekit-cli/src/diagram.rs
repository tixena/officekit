//! The editor's diagram callback: mermaid drawn by `merman`, its text as outlines.

use core::future;

use merman::svg::export::{NativeFontContext, NativeFontLimits, bundled_font_data};
use merman::{OperationControl, Renderer};
use officekit_markdown::{DiagramRenderer, RenderError};

/// Draws mermaid with `merman` and its bundled fonts; touches no file and runs no program.
pub struct Mermaid {
    renderer: Renderer,
}

impl Mermaid {
    /// The renderer, its fonts loaded from the bytes `merman` bundles.
    ///
    /// # Errors
    ///
    /// The reason the fonts or the renderer could not be set up.
    pub fn new() -> Result<Self, String> {
        let control = OperationControl::new();
        let fonts = NativeFontContext::from_font_bytes(
            bundled_font_data(),
            NativeFontLimits::default(),
            &control,
        )
        .map_err(|error| error.to_string())?;
        let renderer = Renderer::builder()
            .with_native_font_context(fonts)
            .map_err(|error| error.to_string())?
            .build()
            .map_err(|error| error.to_string())?;
        Ok(Self { renderer })
    }
}

impl DiagramRenderer for Mermaid {
    fn render(
        &self,
        language: &str,
        source: &str,
    ) -> impl Future<Output = Result<Vec<u8>, RenderError>> + Send {
        let drawn = if language == "mermaid" {
            self.renderer
                .render_outlined_svg(source)
                .map(|svg| svg.svg().as_bytes().to_vec())
                .map_err(|error| RenderError::new(&error.to_string()))
        } else {
            Err(RenderError::new(&format!("{language} is not mermaid")))
        };
        future::ready(drawn)
    }
}
