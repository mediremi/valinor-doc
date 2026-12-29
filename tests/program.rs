//! The program: what goes in and out of it, and its limits.

mod made;

use made::{cfb, docx, files, p, pack, whole, zip, Doc};
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str], file: &[u8]) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_valinor-doc"))
        .args(args)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It may end without reading it all
    let _ = program.stdin.take().unwrap().write_all(file);
    program.wait_with_output().unwrap()
}

#[test]
fn pages_are_told_apart_by_their_lengths() {
    let body = p("año") + "<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>" + &p("x");
    let output = run(&["pages"], &docx(&body));
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"\0\0\0\0\0\0\0\x02\0\0\0\x04a\xc3\xb1o\0\0\0\x01x");
}

#[test]
fn it_only_says_why_not_by_its_status() {
    let mut protected = Doc::new("secreto\r");
    protected.flags = 0x0100;
    let whole = docx(&p("secreto"));
    let bomb = zip(&[("word/document.xml", &vec![b' '; 200 << 20])], true);
    for (args, file, status) in [
        (vec![], &whole[..], 2),
        (vec!["pages", "x"], &whole, 2),
        (vec!["pages"], &protected.file(), 3),
        (vec!["pages"], &whole[..whole.len() - 40], 4),
        (vec!["pages"], &bomb, 5),
        (vec!["pages"], &cfb(&[("Workbook", b"secreto")]), 6),
        (vec!["pages"], b"secreto", 6),
    ] {
        let output = run(&args, file);
        assert_eq!(output.status.code(), Some(status));
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }
}

#[test]
fn a_template_and_its_pictures_are_all_that_is_written() {
    let gif = b"GIF89a.";
    let parts: [(&str, &str, &[u8]); 2] = [("image", "a.gif", gif), ("image", "b.gif", b"BM")];
    let file = pack(&files(&p("secreto"), &parts));
    let output = run(&["template"], &file);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.starts_with(b"{\"parts\":[") && output.stdout.ends_with(b"]}"));
    assert_eq!(run(&["picture", "0"], &file).stdout, gif);

    let changed = whole("<w:p><w:ins/></w:p>");
    for (args, file, status) in [
        (vec!["picture"], &file[..], 2),
        (vec!["picture", "x"], &file, 2),
        (vec!["picture", "2"], &file, 7),
        (vec!["template"], &changed, 8),
        (vec!["template"], &Doc::new("secreto\r").file(), 9),
        (vec!["picture", "1"], &file, 10),
    ] {
        let output = run(&args, file);
        assert_eq!(output.status.code(), Some(status));
        assert!(output.stdout.is_empty() && output.stderr.is_empty());
    }
}

/// Few things take as much memory for their size as sections do.
#[test]
fn it_ends_by_itself_when_it_has_too_much_memory() {
    let sections = "<sectPr/>".repeat(12_000_000);
    assert_eq!(run(&["pages"], &docx(&sections)).status.code(), Some(5));
}
