//! The editor's diagram callback: mermaid drawn by `merman`, its text as outlines.

use core::future;

use merman::svg::export::{NativeFontContext, NativeFontLimits, bundled_font_data};
use merman::{OperationControl, Renderer};
use officekit_markdown::{DiagramRenderer, RenderError};
use officekit_xml::element::{Attribute, Element, Node};
use officekit_xml::name::{Namespace, QName};
use officekit_xml::parse::parse;
use officekit_xml::write::WriteOptions;

const SVG: &str = "http://www.w3.org/2000/svg";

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
                .map_err(|error| RenderError::new(&error.to_string()))
                .and_then(|svg| for_word(svg.svg().as_bytes()))
        } else {
            Err(RenderError::new(&format!("{language} is not mermaid")))
        };
        future::ready(drawn)
    }
}

/// merman's SVG as Word draws it: Word leaves out an element under a `filter` along with the
/// filter, and a transparent picture keeps its dark labels unreadable in dark mode.
fn for_word(svg: &[u8]) -> Result<Vec<u8>, RenderError> {
    let mut document = parse(svg).map_err(|error| RenderError::new(&error.to_string()))?;
    without_filters(&mut document.root);
    let background = white_background(&document.root);
    document.root.children.insert(0, Node::Element(background));
    Ok(document.to_xml(WriteOptions::default()))
}

fn white_background(root: &Element) -> Element {
    let none = Namespace::None;
    let [x, y, width, height] = root
        .attribute(&none, "viewBox")
        .map(|view_box| view_box.split_whitespace().collect::<Vec<_>>())
        .and_then(|parts| <[&str; 4]>::try_from(parts).ok())
        .unwrap_or_else(|| {
            [
                "0",
                "0",
                root.attribute(&none, "width").unwrap_or("0"),
                root.attribute(&none, "height").unwrap_or("0"),
            ]
        });
    let mut rect = Element::new(QName::unprefixed("rect", SVG));
    for (name, value) in [
        ("x", x),
        ("y", y),
        ("width", width),
        ("height", height),
        ("fill", "#ffffff"),
    ] {
        rect.attributes.push(Attribute::new(
            QName::unprefixed(name, ""),
            value.to_owned(),
        ));
    }
    rect
}

fn without_filters(element: &mut Element) {
    element
        .attributes
        .retain(|attribute| &*attribute.name.local != "filter");
    element
        .children
        .retain(|node| !matches!(node, Node::Element(child) if &*child.name.local == "filter"));
    for node in &mut element.children {
        if let Node::Element(child) = node {
            without_filters(child);
        }
    }
}

#[cfg(test)]
mod tests;
