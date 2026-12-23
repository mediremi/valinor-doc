//! Reads any compound file, or any two streams of a .doc: the length of the
//! first in 16 bits, and then both.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|input: &[u8]| {
    if input.starts_with(b"\xd0\xcf\x11\xe0") {
        let _ = valinor_doc::read(input);
    } else if let Some((length, streams)) = input.split_first_chunk() {
        let length = u16::from_le_bytes(*length) as usize;
        if let Some((word, table)) = streams.split_at_checked(length) {
            let _ = valinor_doc::fuzzing::doc(word, table);
        }
    }
});
