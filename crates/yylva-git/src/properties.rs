//! Exhaustive checks over small generated domains. All inputs stay in memory.
use super::{display, validate_patch_paths, validate_relative_path, workspace::parse_porcelain_z};
use yylva_core::DiffRowKind;

const NAMES: &[&str] = &[
    "a",
    ".env",
    "a..b",
    " leading ",
    "x\ty",
    "x\ny",
    "💡",
    "é",
    "e\u{301}",
    "-n",
    ":name",
];

#[test]
fn traversal_components_are_rejected_in_any_position_and_header() {
    for name in NAMES {
        for separator in ["/", "\\"] {
            for component in [".", ".."] {
                for path in [
                    format!("{component}{separator}{name}"),
                    format!("{name}{separator}{component}"),
                    format!("{name}{separator}{component}{separator}f"),
                ] {
                    assert!(validate_relative_path(&path).is_err());
                }
            }
            assert!(validate_relative_path(&format!("a{separator}{name}")).is_ok());
        }
    }
    for marker in [
        "--- ",
        "+++ ",
        "rename to ",
        "rename from ",
        "copy to ",
        "copy from ",
    ] {
        for path in [
            "../bad",
            "a/../bad",
            "a\\..\\bad",
            "/absolute",
            "a/null\0byte",
        ] {
            let header = format!("{marker}{path}\r\n");
            assert!(validate_patch_paths(&header).is_err(), "{header:?}");
            let content = format!("@@ -1 +1 @@\r\n+{header}");
            assert!(validate_patch_paths(&content).is_ok());
            assert!(
                validate_patch_paths(&format!("{content}diff --git a/a b/b\n{header}")).is_err()
            );
        }
    }
}

#[test]
fn porcelain_rename_pairs_keep_destination_first_and_consume_exactly_two_names() {
    for from in NAMES {
        for to in NAMES {
            for xy in ["R ", " R", "C ", " C", "RM"] {
                let frame = format!(
                    "## main...origin/main [ahead 2, behind 3]\0{xy} {to}\0{from}\0?? file\0"
                );
                let (ahead, behind, entries) = parse_porcelain_z(frame.as_bytes()).unwrap();
                assert_eq!((ahead, behind, entries.len()), (2, 3, 2));
                assert_eq!(entries[0].old_path.as_deref(), Some(*from));
                assert_eq!(entries[0].path, *to);
                assert!(entries[1].untracked);
                assert_eq!(entries[1].path, "file");
            }
        }
    }
}

#[test]
fn malformed_porcelain_cannot_split_a_codepoint_or_drop_a_name() {
    for frame in [
        "??é\0",
        "é file\0",
        "?? \0",
        "?? file",
        "R  dest\0",
        "R  dest\0\0",
    ] {
        assert!(parse_porcelain_z(frame.as_bytes()).is_err(), "{frame:?}");
    }
}

#[test]
fn non_utf8_bytes_are_never_lossily_mapped_to_a_different_name() {
    for byte in 128..=255 {
        for prefix in [b"?? ".as_slice(), b"R  dest\0"] {
            let status = [prefix, &[byte, 0]].concat();
            assert!(parse_porcelain_z(&status).is_err());
        }
        let frame = [
            b":100644 100644 aaaa bbbb M\0".as_slice(),
            &[byte],
            b"\x001\t0\t",
            &[byte],
            b"\0\0diff --git a/x b/x\n",
        ]
        .concat();
        assert!(display::parse_git_diff("", &frame).is_err());
    }
}

#[test]
fn raw_and_numstat_pairs_must_agree_even_for_binary_and_control_characters() {
    for from in NAMES {
        for to in NAMES {
            for status in ["R100", "C075"] {
                for binary in [false, true] {
                    let counts = if binary { "-\t-" } else { "1\t1" };
                    let body = if binary {
                        "GIT binary patch\nliteral 0\n"
                    } else {
                        "@@ -1 +1 @@\n-a\r\n+diff --git x y\r\n"
                    };
                    let patch = format!("diff --git a/old b/new\n{body}");
                    let raw =
                        format!(":100644 100644 aaaa bbbb {status}\0{from}\0{to}\0{counts}\t\0");
                    let frame = format!("{raw}{from}\0{to}\0\0{patch}");
                    let diff = display::parse_git_diff("", frame.as_bytes()).unwrap();
                    let [file] = diff.files.as_slice() else {
                        panic!("expected exactly one file")
                    };
                    assert_eq!(file.path, *to);
                    assert_eq!(file.old_path.as_deref(), Some(*from));
                    assert_eq!(file.patch, patch);
                    assert_eq!(file.is_binary, binary);
                    assert_eq!(file.rows[0].kind == DiffRowKind::Binary, binary);
                    for pair in [format!("{from}!\0{to}"), format!("{from}\0{to}!")] {
                        let bad = format!("{raw}{pair}\0\0{patch}");
                        assert!(display::parse_git_diff("", bad.as_bytes()).is_err());
                    }
                }
            }
        }
    }
}

#[test]
fn mixed_hunks_count_each_side_independently_for_lf_and_crlf() {
    for newline in ["\n", "\r\n"] {
        for start in [0u32, 1, 123, u32::MAX - 1] {
            // All length-four edit scripts over context, deletion and addition.
            for mut script in 0..3usize.pow(4) {
                let mut body = String::new();
                let mut expected = Vec::new();
                let (mut old, mut new) = (start, 9u32);
                for _ in 0..4 {
                    let marker = [' ', '-', '+'][script % 3];
                    script /= 3;
                    body.push_str(&format!("{marker}é{newline}"));
                    expected.push((
                        (marker != '+').then_some(old),
                        (marker != '-').then_some(new),
                    ));
                    if marker != '+' {
                        old = old.saturating_add(1);
                    }
                    if marker != '-' {
                        new += 1;
                    }
                }
                let old_count = expected.iter().filter(|(old, _)| old.is_some()).count();
                let new_count = expected.iter().filter(|(_, new)| new.is_some()).count();
                let patch = format!("@@ -{start},{old_count} +9,{new_count} @@{newline}{body}");
                let rows = display::build_diff_rows("x.txt", &patch, false);
                assert_eq!(rows.len(), 5);
                for (row, numbers) in rows[1..].iter().zip(expected) {
                    assert_eq!((row.old_line, row.new_line), numbers);
                    assert_eq!(row.text, "é");
                }
            }
        }
    }
}

#[test]
fn replay_synthetic_git_fuzz_seeds() {
    // Explicit, compile-time paths only. Never open a path taken from a seed.
    let seeds: &[&[u8]] = &[
        include_bytes!("../../../fuzz/seeds/git/invalid-xy"),
        include_bytes!("../../../fuzz/seeds/git/invalid-utf8"),
        include_bytes!("../../../fuzz/seeds/git/porcelain"),
        include_bytes!("../../../fuzz/seeds/git/rename"),
        include_bytes!("../../../fuzz/seeds/git/text"),
        include_bytes!("../../../fuzz/seeds/git/traversal"),
    ];
    for seed in seeds {
        super::fuzz_git(seed);
    }
}
