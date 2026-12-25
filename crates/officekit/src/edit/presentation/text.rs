//! Text replaced in a `DrawingML` paragraph, whose line breaks and fields stand beside its runs.

use officekit_xml::element::{Element, Node};

use crate::edit::EditError;
use crate::edit::address::{Address, Position};
use crate::edit::operation::{TextRange, text_range};
use crate::edit::session::Session;
use crate::edit::text::{ParagraphText, TextMarkup};
use crate::edit::tree::{A, at, at_mut, is_named, mark, path_of, qname, take_marks};
use crate::pptx::Pptx;

/// Replace the text from `start` to `end` with `text`.
///
/// # Errors
///
/// The errors of [`text_range`], and [`EditError::Position`] for a stretch that holds part of a
/// field.
pub fn replace_text(
    session: &mut Session<Pptx>,
    start: &Position,
    end: &Position,
    text: &str,
) -> Result<(), EditError> {
    let range = text_range(session, TextMarkup::Drawing, start, end)?;
    let class = session.class();
    let root = &mut session.tree(&start.run.part)?.root;
    if let Some(field) = cut_field(root, &range) {
        let address = Address::new(start.run.part.clone(), path_of(root, field, class));
        return Err(EditError::Position(format!(
            "{address} is a field, and its text is replaced whole or not at all"
        )));
    }
    replace(
        root,
        &range.paragraph,
        &range.shown,
        &range.first,
        (range.from, range.to),
        text,
    );
    Ok(())
}

/// The place of a field `range` starts in or overlaps without covering it.
fn cut_field<'range>(root: &Element, range: &'range TextRange) -> Option<&'range [usize]> {
    let (from, to) = (range.from, range.to);
    range
        .shown
        .runs
        .iter()
        .filter(|run| at(root, &run.loc).is_some_and(|element| is_named(element, A, "fld")))
        .find(|run| {
            let stop = run.start + run.len;
            let touched = run.loc == range.first || run.overlaps(from, to);
            let covered = from < to && from <= run.start && stop <= to;
            touched && !covered
        })
        .map(|run| run.loc.as_slice())
}

/// Replace the characters `from..to` of the `a:p` at `paragraph` with `text`, in the formatting of
/// the run at `first`.
fn replace(
    root: &mut Element,
    paragraph: &[usize],
    shown: &ParagraphText,
    first: &[usize],
    (from, to): (usize, usize),
    text: &str,
) {
    let Some(holder) = at_mut(root, paragraph) else {
        return;
    };
    let characters: Vec<char> = shown.text.chars().collect();
    // From last to first, so that no change moves a run still to be changed.
    for run in shown.runs.iter().rev() {
        let stop = run.start + run.len;
        let is_first = run.loc == first;
        if !is_first && !run.overlaps(from, to) {
            continue;
        }
        let Some(&index) = run.loc.last() else {
            continue;
        };
        let Some(Node::Element(element)) = holder.children.get_mut(index) else {
            continue;
        };
        let before: String = characters[run.start..from.clamp(run.start, stop)]
            .iter()
            .collect();
        let after: String = characters[to.clamp(run.start, stop)..stop].iter().collect();
        if is_first {
            let mut nodes = runs_of(element, &[&before, text, &after].concat());
            if let Some(Node::Element(written)) = nodes.first_mut() {
                mark(written);
            }
            holder.children.splice(index..=index, nodes);
        } else if before.is_empty() && after.is_empty() {
            holder.children.remove(index);
        } else {
            set_text(element, [before, after].concat());
        }
    }
}

/// The nodes `text` gives in the formatting of `run`: an `a:r` per line, an `a:br` between two,
/// each with a copy of `run`'s `a:rPr`. An empty line gives no `a:r`, except the only one. A
/// carriage return adds nothing.
fn runs_of(run: &Element, text: &str) -> Vec<Node> {
    let mut source = run.clone();
    take_marks(&mut source);
    let shown = text.replace('\r', "");
    let mut nodes = Vec::new();
    for (index, line) in shown.split('\n').enumerate() {
        if index > 0 {
            nodes.push(Node::Element(formatted(&source, "br")));
        }
        if !line.is_empty() || shown.is_empty() {
            let mut written = formatted(&source, "r");
            let mut content = Element::new(qname(&source.name.prefix, "t", A));
            if !line.is_empty() {
                content.children.push(Node::Text(line.to_owned()));
            }
            written.children.push(Node::Element(content));
            nodes.push(Node::Element(written));
        }
    }
    nodes
}

/// An `a:` element `local` with the prefix, the declarations and the `a:rPr` of `run`.
fn formatted(run: &Element, local: &str) -> Element {
    let mut element = Element::new(qname(&run.name.prefix, local, A));
    element
        .namespace_declarations
        .clone_from(&run.namespace_declarations);
    element.children.extend(
        run.child_elements()
            .find(|child| is_named(child, A, "rPr"))
            .cloned()
            .map(Node::Element),
    );
    element
}

/// Make `text` the whole text of `run`, in its first `a:t`.
fn set_text(run: &mut Element, text: String) {
    let mut pending = Some(text);
    run.children.retain_mut(|node| {
        let Node::Element(child) = node else {
            return true;
        };
        if !is_named(child, A, "t") {
            return true;
        }
        pending.take().is_some_and(|kept| {
            child.children = vec![Node::Text(kept)];
            true
        })
    });
}
