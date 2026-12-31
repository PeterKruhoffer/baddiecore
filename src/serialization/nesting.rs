//! How deeply a YAML file is nested, found without reading further than it takes to know.
use std::mem::MaybeUninit;

use unsafe_libyaml::{
    YAML_MAPPING_END_EVENT, YAML_MAPPING_START_EVENT, YAML_SEQUENCE_END_EVENT,
    YAML_SEQUENCE_START_EVENT, YAML_STREAM_END_EVENT, YAML_UTF8_ENCODING, yaml_event_delete,
    yaml_event_t, yaml_parser_delete, yaml_parser_initialize, yaml_parser_parse,
    yaml_parser_set_encoding, yaml_parser_set_input_string, yaml_parser_t,
};

/// What `serde_yaml_ng` accepts. It checks only once it has read the whole file.
const MAX_DEPTH: usize = 128;

pub(super) fn is_too_deep(text: &[u8]) -> bool {
    let mut parser = MaybeUninit::<yaml_parser_t>::uninit();
    let parser = parser.as_mut_ptr();
    let mut depth = 0;
    // SAFETY: the parser is initialized before its first use and deleted once, and `text`
    // outlives it. An event is read only after a call that filled it in.
    unsafe {
        if yaml_parser_initialize(parser).fail {
            return false;
        }
        yaml_parser_set_encoding(parser, YAML_UTF8_ENCODING);
        yaml_parser_set_input_string(parser, text.as_ptr(), text.len() as u64);
        while depth <= MAX_DEPTH {
            let mut event = MaybeUninit::<yaml_event_t>::uninit();
            let event = event.as_mut_ptr();
            // Malformed text, which the caller's own reading reports.
            if yaml_parser_parse(parser, event).fail {
                break;
            }
            let kind = (*event).type_;
            yaml_event_delete(event);
            match kind {
                YAML_SEQUENCE_START_EVENT | YAML_MAPPING_START_EVENT => depth += 1,
                YAML_SEQUENCE_END_EVENT | YAML_MAPPING_END_EVENT => depth -= 1,
                YAML_STREAM_END_EVENT => break,
                _ => {}
            }
        }
        yaml_parser_delete(parser);
    }
    depth > MAX_DEPTH
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_yaml_reader_refuses_is_too_deep() {
        for depth in [1, MAX_DEPTH - 1, MAX_DEPTH, MAX_DEPTH + 1, MAX_DEPTH + 2] {
            for (open, close) in [("[", "]"), ("{a: ", "}"), ("- ", "")] {
                let text = format!("{}x{}", open.repeat(depth), close.repeat(depth));
                let read = serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&text);
                assert_eq!(
                    is_too_deep(text.as_bytes()),
                    read.is_err(),
                    "{open} {depth}"
                );
            }
        }
        let wide = "- [a, {b: c}]\n".repeat(MAX_DEPTH * 2);
        assert!(!is_too_deep(wide.as_bytes()));
        assert!(!is_too_deep(b"a: ["));
    }
}
