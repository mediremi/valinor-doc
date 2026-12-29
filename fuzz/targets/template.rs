//! Describes any zip, or a .docx of any parts, which are apart by a zero byte.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "../../tests/made/mod.rs"]
mod made;

fuzz_target!(|input: &[u8]| {
    if input.starts_with(b"PK") {
        let _ = valinor_doc::template(input);
        return;
    }
    let file = made::pack(&made::parts_of(input));
    if let Ok(json) = valinor_doc::template(&file) {
        assert!(json.starts_with('{') && json.ends_with('}'));
        // JSON has no such numbers
        let outside = outside_strings(&json);
        assert!(!outside.contains("NaN") && !outside.contains("inf"));
        let _ = valinor_doc::picture(&file, 0);
    }
});

/// JSON without what its strings say.
fn outside_strings(json: &str) -> String {
    let mut is_inside = false;
    let mut is_escaped = false;
    json.chars()
        .filter(|&c| {
            let was_inside = is_inside;
            if c == '"' && !is_escaped {
                is_inside = !is_inside;
            }
            is_escaped = was_inside && !is_escaped && c == '\\';
            !was_inside
        })
        .collect()
}
