#![no_main]

libfuzzer_sys::fuzz_target!(|input: &[u8]| yylva_git::fuzz_git(input));
