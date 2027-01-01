use ime_engine::keys::Key;
use ime_engine::types::{EditorKind, Language, Operation, Session, Update};
use ime_engine::{Request, ffi::*};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
enum Reply {
    Update(Update),
}

#[test]
fn c_boundary_decodes_messagepack_and_preserves_utf8_and_nul() {
    unsafe {
        assert_eq!(fumo_ime_abi_version(), 2);
        let mut error = std::ptr::null_mut();
        let engine = fumo_ime_create(std::ptr::null(), &mut error);
        assert!(!engine.is_null() && error.is_null());
        let mut requests = vec![Request::Start {
            language: Language::Latin,
            session: Session {
                kind: EditorKind::Password,
                ..Session::default()
            },
        }];
        requests.extend(['中', '😀', '\0'].map(|character| Request::Press {
            key: Key::from_char(character),
            uppercase: false,
            x: -1,
            y: -1,
        }));
        let mut committed = String::new();
        for request in requests {
            let encoded = rmp_serde::to_vec_named(&request).unwrap();
            let bytes = fumo_ime_request(engine, encoded.as_ptr(), encoded.len());
            let decoded: Result<Reply, String> =
                rmp_serde::from_slice(std::slice::from_raw_parts(bytes.data, bytes.len)).unwrap();
            fumo_ime_bytes_free(bytes);
            let Reply::Update(update) = decoded.unwrap();
            for operation in update.operations {
                if let Operation::Commit { text } = operation {
                    committed.push_str(&text);
                }
            }
        }
        assert_eq!(committed, "中😀\0");
        let invalid = [0xc1];
        let bytes = fumo_ime_request(engine, invalid.as_ptr(), invalid.len());
        let result: Result<Reply, String> =
            rmp_serde::from_slice(std::slice::from_raw_parts(bytes.data, bytes.len)).unwrap();
        assert!(result.is_err());
        fumo_ime_bytes_free(bytes);
        fumo_ime_destroy(engine);
    }
}
