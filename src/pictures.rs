//! What a document draws besides its text: pictures, and the size and place of these
//! and of shapes and charts. DrawingML has them now, and VML had them before.

use crate::json::Json;
use crate::package::Package;
use crate::tree::Tree;
use crate::zip::{simple, Zip};
use crate::{Refusal, Result};
use std::collections::HashMap;

/// A browser needs the whole picture before it can show it
const MAX_PICTURE: usize = 10 * 1024 * 1024;

/// Lengths of DrawingML are in English metric units
const EMU_PER_POINT: f64 = 12_700.0;

/// 22 inches, the largest that a page is
const MAX_POINTS: f64 = 1_584.0;

/// The kind of a picture that a browser can show, by its first bytes.
fn kind(start: &[u8]) -> Option<&'static str> {
    if start.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if start.starts_with(b"\xff\xd8\xff") {
        Some("jpeg")
    } else if start.starts_with(b"GIF87a") || start.starts_with(b"GIF89a") {
        Some("gif")
    } else {
        None
    }
}

/// The pictures of a document's parts.
pub struct Pictures {
    names: Vec<String>,
    numbers: HashMap<String, usize>,
    /// None if it can't be shown
    pub kinds: Vec<Option<&'static str>>,
}

impl Pictures {
    pub fn find(package: &Package) -> Result<Self> {
        let mut pictures = Self {
            names: Vec::new(),
            numbers: HashMap::new(),
            kinds: Vec::new(),
        };
        let all = package
            .parts
            .iter()
            .flat_map(|part| &part.relations.by_kind);
        for (_, name) in all.filter(|(kind, _)| kind.ends_with("/image")) {
            if pictures.numbers.contains_key(&simple(name)) {
                continue;
            }
            // Its content is only checked when it's asked for
            let start = package.zip.start_of(name, 8)?;
            let (start, size) = start.unwrap_or_default();
            pictures.numbers.insert(simple(name), pictures.names.len());
            pictures.names.push(name.clone());
            pictures
                .kinds
                .push(kind(&start).filter(|_| size <= MAX_PICTURE));
        }
        Ok(pictures)
    }

    pub fn read(&self, zip: &mut Zip, number: usize) -> Result<Vec<u8>> {
        let name = self.names.get(number).ok_or(Refusal::NotThere)?;
        if self.kinds[number].is_none() {
            return Err(Refusal::NotShown);
        }
        let picture = zip.read(name)?.ok_or(Refusal::NotShown)?;
        if picture.len() > MAX_PICTURE {
            return Err(Refusal::NotShown);
        }
        Ok(picture)
    }

    /// The number of the one that can be shown by this name.
    fn number(&self, name: &str) -> Option<usize> {
        let number = *self.numbers.get(&simple(name))?;
        self.kinds[number].map(|_| number)
    }
}

/// What an object is, from the elements in it.
pub struct Object {
    pub kind: &'static str,
    /// The element that says which picture it is
    image: Option<usize>,
    /// Those with its paragraphs
    pub texts: Vec<usize>,
}

impl Object {
    pub fn read(tree: &Tree, element: usize) -> Self {
        let mut images = Vec::new();
        let mut texts = Vec::new();
        let (mut has_shape, mut has_chart) = (false, false);
        let mut text_end = 0;
        for inner in tree
            .descendants(element)
            .filter(|_| !tree.is(element, "ruby"))
        {
            // Its text has objects of its own
            if inner < text_end {
                continue;
            }
            match (tree.words_name(inner), tree.elements[inner].name) {
                (Some("txbxContent"), _) => {
                    texts.push(inner);
                    text_end = tree.elements[inner].next;
                },
                (None, "blip" | "imagedata") => images.push(inner),
                (None, "wsp" | "textpath") => has_shape = true,
                (None, "chart") => has_chart = true,
                _ => (),
            }
        }
        let is_picture = images.len() == 1 && texts.is_empty() && !has_shape;
        Self {
            kind: match tree.elements[element].name {
                "oMath" | "oMathPara" => "equation",
                _ if is_picture => "picture",
                _ if has_chart => "chart",
                _ => "shape",
            },
            image: images.first().copied().filter(|_| is_picture),
            texts,
        }
    }

    /// Writes its size, its place and its picture. It says whether it's all there.
    pub fn write(
        &self,
        json: &mut Json,
        tree: &Tree,
        element: usize,
        targets: &HashMap<String, String>,
        pictures: &Pictures,
    ) -> bool {
        let mut picture = None;
        if let Some(image) = self.image {
            let id = tree
                .attribute(image, "embed")
                .or(tree.attribute(image, "id"));
            let name = id.and_then(|id| targets.get(&id));
            picture = name.and_then(|name| pictures.number(name));
            if let Some(number) = picture {
                json.key("picture").number(number as f64);
            }
        }
        if tree.is(element, "drawing") {
            write_drawing(json, tree, element, self.image);
        } else {
            write_vml(json, tree, element, self.image);
        }
        picture.is_some()
    }
}

fn write_length(json: &mut Json, key: &str, points: f64) {
    json.key(key).number(points.clamp(-MAX_POINTS, MAX_POINTS));
}

fn write_alternative(json: &mut Json, text: Option<String>) {
    if let Some(text) = text.filter(|text| !text.is_empty()) {
        json.key("alt").string(&text);
    }
}

/// What's cut from each side, as parts of the whole.
fn write_crop(json: &mut Json, crop: [f64; 4]) {
    if crop.iter().any(|&side| side != 0.0) {
        json.key("crop").open('[');
        for side in crop {
            // It's a percentage, as two decimals are few for a part of one
            json.number(side.clamp(-10.0, 10.0) * 100.0);
        }
        json.close(']');
    }
}

fn write_drawing(json: &mut Json, tree: &Tree, element: usize, image: Option<usize>) {
    let named = |of: usize, name: &'static str| {
        tree.children(of)
            .find(move |&child| tree.elements[child].name == name)
    };
    let points = |of, name| tree.number(of, name).map(|emu: f64| emu / EMU_PER_POINT);
    let Some(frame) = tree.children(element).next() else {
        return;
    };
    if let Some(extent) = named(frame, "extent") {
        write_length(json, "width", points(extent, "cx").unwrap_or(0.0));
        write_length(json, "height", points(extent, "cy").unwrap_or(0.0));
    }
    if let Some(about) = named(frame, "docPr") {
        write_alternative(json, tree.attribute(about, "descr"));
    }
    let crop = image.and_then(|image| {
        let mut around = tree.children(tree.elements[image].parent?);
        around.find(|&child| tree.elements[child].name == "srcRect")
    });
    if let Some(crop) = crop {
        let side = |name| tree.number::<f64>(crop, name).unwrap_or(0.0) / 100_000.0;
        write_crop(json, ["l", "t", "r", "b"].map(side));
    }
    if tree.elements[frame].name != "anchor" {
        return;
    }
    json.key("anchor").open('{');
    for (key, name) in [("x", "positionH"), ("y", "positionV")] {
        // It's in alternatives if it's a percentage, which newer Words have, with a
        // length to fall back to
        let places = tree
            .children(frame)
            .filter(|&child| [name, "AlternateContent"].contains(&tree.elements[child].name))
            .flat_map(|child| child..tree.elements[child].next);
        let mut from = String::new();
        let mut found = None;
        for inner in places {
            match tree.elements[inner].name {
                of if of == name => {
                    from = tree.attribute(inner, "relativeFrom").unwrap_or_default();
                },
                "align" | "posOffset" if !from.is_empty() => {
                    found = Some(inner);
                    break;
                },
                _ => (),
            }
        }
        json.key(key).open('{');
        json.key("from").string(&from);
        let value = found
            .and_then(|found| tree.text(found).ok())
            .unwrap_or_default();
        if found.is_some_and(|found| tree.elements[found].name == "align") {
            json.key("align").string(value.trim());
        } else {
            let offset = value.trim().parse().unwrap_or(0.0) / EMU_PER_POINT;
            write_length(json, "offset", offset);
        }
        json.close('}');
    }
    let wrap = tree
        .children(frame)
        .find_map(|child| match tree.elements[child].name {
            "wrapSquare" => Some("square"),
            "wrapTight" => Some("tight"),
            "wrapThrough" => Some("through"),
            "wrapTopAndBottom" => Some("top_bottom"),
            _ => None,
        });
    json.key("wrap").string(wrap.unwrap_or("none"));
    let is_behind = tree.attribute(frame, "behindDoc");
    json.flag("behind", matches!(is_behind.as_deref(), Some("1" | "true")));
    json.close('}');
}

fn write_vml(json: &mut Json, tree: &Tree, element: usize, image: Option<usize>) {
    let shape = tree.descendants(element).find_map(|inner| {
        let style = tree.attribute(inner, "style")?;
        (tree.elements[inner].name != "shapetype").then_some((inner, style))
    });
    let Some((shape, style)) = shape else {
        return;
    };
    let value = |name: &str| {
        let mut all = style.split(';').filter_map(|one| one.split_once(':'));
        all.find(|(key, _)| key.trim() == name)
            .map(|(_, value)| value.trim())
    };
    let points = |name| value(name).and_then(css_points);
    let width = points("width").unwrap_or(0.0);
    let is_rule = matches!(tree.attribute(shape, "hr").as_deref(), Some("t" | "true" | "1"));
    // A horizontal line without one goes across the column
    if width != 0.0 || !is_rule {
        write_length(json, "width", width);
    }
    write_length(json, "height", points("height").unwrap_or(0.0));
    write_alternative(json, tree.attribute(shape, "alt"));
    if let Some(image) = image {
        let side = |name| {
            let side = tree.attribute(image, name).unwrap_or_default();
            // In 65,536ths if it ends in an f
            match side.strip_suffix('f') {
                Some(side) => side.parse().unwrap_or(0.0) / 65_536.0,
                None => side.parse().unwrap_or(0.0),
            }
        };
        write_crop(json, ["cropleft", "croptop", "cropright", "cropbottom"].map(side));
    }
    if value("position") != Some("absolute") {
        return;
    }
    json.key("anchor").open('{');
    for (key, side, from, align, whole) in [
        (
            "x",
            "margin-left",
            "mso-position-horizontal-relative",
            "mso-position-horizontal",
            "column",
        ),
        (
            "y",
            "margin-top",
            "mso-position-vertical-relative",
            "mso-position-vertical",
            "paragraph",
        ),
    ] {
        json.key(key).open('{');
        let from = value(from).filter(|&from| from != "text").unwrap_or(whole);
        json.key("from").string(from);
        match value(align).filter(|&align| align != "absolute") {
            Some(align) => json.key("align").string(align),
            None => write_length(json, "offset", points(side).unwrap_or(0.0)),
        }
        json.close('}');
    }
    let wrap = tree
        .descendants(shape)
        .find(|&inner| tree.elements[inner].name == "wrap");
    let wrap = wrap.and_then(|wrap| tree.attribute(wrap, "type"));
    json.key("wrap").string(match wrap.as_deref() {
        Some("square") => "square",
        Some("tight") => "tight",
        Some("through") => "through",
        Some("topAndBottom") => "top_bottom",
        _ => "none",
    });
    json.flag("behind", value("z-index").is_some_and(|index| index.starts_with('-')));
    json.close('}');
}

/// A length such as "12.5pt". Without a unit, it's in pixels.
fn css_points(length: &str) -> Option<f64> {
    let digits = length.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%');
    let number: f64 = digits.trim().parse().ok()?;
    let unit = match &length[digits.len()..] {
        "pt" => 1.0,
        "in" => 72.0,
        "cm" => 72.0 / 2.54,
        "mm" => 72.0 / 25.4,
        "pc" => 12.0,
        "" | "px" => 0.75,
        _ => return None,
    };
    number.is_finite().then_some(number * unit)
}
