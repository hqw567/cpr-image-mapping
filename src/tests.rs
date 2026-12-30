//! 测试图片路由、JSON 和表单数据保真

use super::*;
use gateway_plugin_sdk::call::middleware::http::Version;
use model::Format;

fn settings(enabled: bool, src: &str, dst: &str) -> Rules {
    Rules::read(&serde_json::json!({"mode":if enabled {"同时处理"} else {"仅参数"},"source":src,"target":dst})).unwrap()
}

fn mapping() -> Rules {
    let m: serde_json::Value = serde_json::from_slice(MANIFEST).unwrap();
    let mut config = serde_json::json!({});
    for (k, v) in m["configurationSchema"]["properties"].as_object().unwrap() {
        config[k] = v["default"].clone();
    }
    config["mode"] = "仅映射".into();
    Rules::read(&config).unwrap()
}

fn header(name: &str, value: &str) -> MiddlewareHeader {
    MiddlewareHeader {
        name: name.into(),
        value: value.as_bytes().to_vec(),
    }
}

#[test]
fn package_scope_and_method_are_narrow() {
    let m: serde_json::Value = serde_json::from_slice(MANIFEST).unwrap();
    let paths = m["contributes"]["middleware"]["httpPaths"]
        .as_array()
        .unwrap();
    assert_eq!(paths.len(), 2);
    for url in ["/v1/images/generations", "/v1/images/edits"] {
        assert!(paths.iter().any(|p| p == url));
        assert!(eligible("POST", &format!("{url}?client=test"), &[]));
        assert!(!eligible("GET", url, &[]));
        assert!(!eligible(
            "POST",
            url,
            &[header("Content-Encoding", "gzip")]
        ));
        assert!(!eligible("POST", url, &[header("Trailer", "test")]));
    }
    for url in [
        "/v1/responses",
        "/v1/images/edits/",
        "/v1/images/generations/x",
        "/api/admin/settings",
        "/v1/chat/completions",
    ] {
        assert!(!eligible("POST", url, &[]));
    }
}

#[test]
fn json_preserves_bytes_unicode_and_extensions() {
    let source = r#" { "prompt": "gpt-image-2 🌁", "model" : "gpt-image-2", "n":90071992547409931234, "stream":true, "x":{"model":"gpt-image-2"}, "x":4.50 } "#;
    let mut buf = source.as_bytes().to_vec();
    assert!(Format::Json.rewrite(&mut buf, &mapping()));
    assert_eq!(
        buf,
        source
            .replacen(
                r#""model" : "gpt-image-2""#,
                r#""model" : "gpt-image-2.6-sunburst""#,
                1
            )
            .as_bytes()
    );
    assert!(!Format::Json.rewrite(&mut buf, &mapping()));
}

#[test]
fn escaped_name_and_value_match_exactly() {
    let mut buf = br#"{"m\u006fdel":"gpt-image-\u0032"}"#.to_vec();
    assert!(Format::Json.rewrite(&mut buf, &mapping()));
    assert_eq!(buf, br#"{"m\u006fdel":"gpt-image-2.6-sunburst"}"#);
}

#[test]
fn no_guessing_or_partial_matches() {
    for input in [
        r#"{"model":"gpt-image-2.6-flare"}"#,
        r#"{"model":"gpt-image-2-2026-04-21"}"#,
        r#"{"model":"GPT-IMAGE-2"}"#,
        r#"{"model":" gpt-image-2"}"#,
        r#"{"model":"gpt-image-2", "model":"gpt-image-2"}"#,
        r#"{"model":"gpt-image-2", "model":"else"}"#,
        r#"{"prompt":"gpt-image-2","nested":{"model":"gpt-image-2"}}"#,
        r#"{"model":"gpt-image-2"} trailing"#,
        r#"{"model":null}"#,
        r#"{"model":4}"#,
        r#"["gpt-image-2"]"#,
        "",
        "{}",
    ] {
        let mut buf = input.as_bytes().to_vec();
        assert!(!Format::Json.rewrite(&mut buf, &mapping()));
        assert_eq!(input.as_bytes(), buf);
    }
}

#[test]
fn multipart_keeps_filename_image_and_prompt() {
    let content_type = br#"multipart/form-data; boundary="AaB03x""#;
    let format = Format::detect(Some(content_type)).unwrap();
    let make = |v: &str| {
        [b"--AaB03x\r\nContent-Disposition: form-data; name=\"image[]\"; filename=\"gpt-image-2;a.png\"\r\nContent-Type: image/png\r\n\r\n\x89PNG\0gpt-image-2\xff\r\n--AaB03x-fake".as_slice(),
        b"\r\n--AaB03x\r\ncontent-disposition: form-data; name=\"model\"\r\n\r\n",
        v.as_bytes(),
        b"\r\n--AaB03x\r\nContent-Disposition: form-data; name=\"prompt\"\r\n\r\ngpt-image-2\r\n--AaB03x--\r\n"].concat()
    };
    let mut blob = make("gpt-image-2");
    assert!(format.rewrite(&mut blob, &mapping()));
    assert_eq!(blob, make("gpt-image-2.6-sunburst"));
    assert!(!format.rewrite(&mut blob, &mapping()));
}

#[test]
fn multipart_ambiguous_or_incomplete_is_intact() {
    let format = Format::detect(Some(b"multipart/form-data; boundary=X")).unwrap();
    let part = "--X\r\nContent-Disposition: form-data; name=model\r\n\r\ngpt-image-2\r\n";
    for input in [
        format!("{part}{part}--X--"),
        part.to_string(),
        part.replace("model", "prompt") + "--X--",
    ] {
        let mut buf = input.as_bytes().to_vec();
        assert!(!format.rewrite(&mut buf, &mapping()));
        assert_eq!(input.as_bytes(), buf);
    }
}

#[tokio::test]
async fn content_length_and_other_headers() {
    let original = br#"{"model":"gpt-image-2"}"#;
    let mut req = HttpRequest {
        method: "POST".into(),
        uri: "/v1/images/generations".into(),
        version: Version::Http11,
        settings: serde_json::Value::Null,
        timeout_ms: None,
        body: HttpBody::from_bytes(original.to_vec()),
        headers: vec![
            header("Content-Type", "application/json; charset=utf-8"),
            header("content-length", &original.len().to_string()),
            header("x-test", "unchanged"),
        ],
    };
    rewrite(&mut req, &mapping()).await.unwrap();
    let Some(HttpFrame::Data(result)) = req.body.read().await.unwrap() else {
        panic!()
    };
    assert_eq!(result, br#"{"model":"gpt-image-2.6-sunburst"}"#);
    assert_eq!(req.headers[1].value, result.len().to_string().as_bytes());
    assert_eq!(req.headers[2].value, b"unchanged");
    assert!(req.body.read().await.unwrap().is_none());
}

#[test]
fn content_types() {
    assert!(Format::detect(Some(b"multipart/form-data")).is_none());
    assert!(Format::detect(Some(b"image/png")).is_none());
    assert!(matches!(Format::detect(None), Some(Format::Json)));
    assert!(matches!(
        Format::detect(Some(b"application/vnd.test+json")),
        Some(Format::Json)
    ));
}

#[test]
fn customized_mapping_is_exact_and_non_recursive() {
    let rule = settings(true, "gpt-image-2.6-flare", "gpt-image-2");
    let mut doc = br#"{"model":"gpt-image-2.6-flare","other":"gpt-image-2.6-flare"}"#.to_vec();
    assert!(Format::Json.rewrite(&mut doc, &rule));
    assert_eq!(
        doc,
        br#"{"model":"gpt-image-2","other":"gpt-image-2.6-flare"}"#
    );
    assert!(!Format::Json.rewrite(&mut doc, &rule));
    let mut form =
        b"--A\r\nContent-Disposition: form-data; name=model\r\n\r\ngpt-image-2.6-flare\r\n--A--"
            .to_vec();
    assert!(Format::Form("A".into()).rewrite(&mut form, &rule));
    assert_eq!(
        form,
        b"--A\r\nContent-Disposition: form-data; name=model\r\n\r\ngpt-image-2\r\n--A--"
    );
}

#[test]
fn switch_off_and_self_mapping_are_passthrough() {
    let raw = br#"{"model":"gpt-image-2"}"#;
    for rule in [
        settings(false, "gpt-image-2", "gpt-image-2.6-flare"),
        settings(true, "gpt-image-2", "gpt-image-2"),
    ] {
        let mut data = raw.to_vec();
        assert!(!rule.active());
        assert!(!Format::Json.rewrite(&mut data, &rule));
        assert_eq!(data, raw);
    }
}

#[test]
fn unsafe_or_missing_model_ids_are_rejected() {
    assert!(Rules::read(&serde_json::json!({"mode":"同时处理"})).is_err());
    for id in [
        "",
        " bad",
        "bad\n",
        "bad\r\npart",
        "quoted\"",
        "a\\b",
        "*",
        &"a".repeat(257),
    ] {
        assert!(
            Rules::read(&serde_json::json!({"mode":"同时处理","source":"gpt-image-2","target":id}))
                .is_err()
        );
    }
}

fn policy(enabled: bool, mode: &str, size: &str, target: &str) -> Rules {
    Rules::read(&serde_json::json!({"mode":if enabled {"同时处理"} else {"仅参数"},"source":"gpt-image-2","target":target,"sizeMode":mode,"sizeValue":size})).unwrap()
}

#[test]
fn force_size_only_affects_the_matching_model() {
    let rule = policy(true, "强制覆盖", "4K", "gpt-image-2.6-sunburst");
    for s in [
        r#"{"size":"1024x1024","model":"gpt-image-2"}"#,
        r#"{"model":"gpt-image-2","size":"auto"}"#,
        r#"{"model":"gpt-image-2"}"#,
        r#"{"model":"gpt-image-2","size":null}"#,
    ] {
        let mut buf = s.as_bytes().to_vec();
        assert!(Format::Json.rewrite(&mut buf, &rule));
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&buf).unwrap(),
            serde_json::json!({"size":"3840x2160","model":"gpt-image-2.6-sunburst"})
        );
        assert_eq!(memchr::memmem::find_iter(&buf, b"\"size\"").count(), 1);
    }
    for raw in [
        r#"{"size":"auto","model":"gpt-image-2.6-flare"}"#,
        r#"{"prompt":"gpt-image-2"}"#,
        r#"{"model":"gpt-image-2","size":"auto","size":null}"#,
    ] {
        let mut buf = raw.as_bytes().to_vec();
        assert!(!Format::Json.rewrite(&mut buf, &rule));
        assert_eq!(buf, raw.as_bytes());
    }
}

#[test]
fn default_preserves_explicit_size_and_keeps_unknown_fields() {
    let rule = policy(true, "默认补齐", "9:16", "gpt-image-2.6-flare");
    let mut existing =
        br#"{ "quality":"high","size" : "1024x1024", "model":"gpt-image-2", "extra":3.00 }"#
            .to_vec();
    assert!(Format::Json.rewrite(&mut existing, &rule));
    assert_eq!(existing,br#"{ "quality":"high","size" : "1024x1024", "model":"gpt-image-2.6-flare", "extra":3.00 }"#);
    for suffix in [
        "",
        r#","size":null"#,
        r#","size":"""#,
        r#","size":"auto""#,
        r#","size":"a\u0075to""#,
    ] {
        let mut text = format!(r#"{{"model":"gpt-image-2"{suffix}}}"#).into_bytes();
        assert!(Format::Json.rewrite(&mut text, &rule));
        assert_eq!(
            text,
            br#"{"model":"gpt-image-2.6-flare","size":"1152x2048"}"#
        );
    }
}

#[test]
fn force_form_size_before_after_or_absent() {
    let part = |name: &str, v: &str| {
        format!("--Y\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{v}\r\n")
    };
    let fmt = Format::Form("Y".into());
    let rule = policy(true, "强制覆盖", "2160x3840", "gpt-image-2.6-sunburst");
    let image = part("prompt", "size=auto gpt-image-2");
    let x = part("model", "gpt-image-2");
    let y = part("model", "gpt-image-2.6-sunburst");
    let old = part("size", "512x512");
    let new = part("size", "2160x3840");
    for (input, expect) in [
        (format!("{x}{old}"), format!("{y}{new}")),
        (format!("{old}{x}"), format!("{new}{y}")),
        (x.clone(), format!("{y}{new}")),
    ] {
        let mut buf = format!("{input}{image}--Y--\r\n").into_bytes();
        assert!(fmt.rewrite(&mut buf, &rule));
        assert_eq!(buf, format!("{expect}{image}--Y--\r\n").as_bytes());
    }
}

#[test]
fn size_policys_work_without_changing_the_model() {
    let raw = br#"{"model":"gpt-image-2","meta":{"size":"auto"}}"#;
    let mut data = raw.to_vec();
    assert!(!Format::Json.rewrite(
        &mut data,
        &policy(false, "保持原样", "4K", "gpt-image-2.6-sunburst")
    ));
    assert_eq!(data, raw);
    assert!(Format::Json.rewrite(
        &mut data,
        &policy(false, "强制覆盖", "2048×2048", "different")
    ));
    assert_eq!(
        data,
        br#"{"model":"gpt-image-2","size":"2048x2048","meta":{"size":"auto"}}"#
    );
}

#[test]
fn invalid_or_unsupported_size_is_rejected() {
    for bad in [
        "4:4",
        "foo",
        "4096x2160",
        "3840x3840",
        "1023x1024",
        "0x0",
        "3840x960",
        "512x512",
        "99999999x99999999",
    ] {
        assert!(Rules::read(&serde_json::json!({"mode":"同时处理","source":"a","target":"b","sizeMode":"强制覆盖","sizeValue":bad})).is_err());
    }
}

fn configured_modes(bg: &str, q: &str) -> Rules {
    Rules::read(&serde_json::json!({
      "mode":"同时处理","source":"gpt-image-2","target":"gpt-image-2.6-sunburst",
      "sizeMode":"强制覆盖","sizeValue":"4K","backgroundMode":bg,"backgroundValue":"transparent",
      "qualityMode":q,"qualityValue":"max"
    }))
    .unwrap()
}

#[test]
fn independent_quality_background_and_size() {
    let original=br#"{"background":"opaque","x":{"quality":"low"},"size":"1024x1024","model":"gpt-image-2","quality":"auto","output_format":"webp"}"#;
    for (mode, quality, expected_bg, expected_q) in [
        ("默认补齐", "默认补齐", "opaque", "max"),
        ("强制覆盖", "保持原样", "transparent", "auto"),
        ("保持原样", "强制覆盖", "opaque", "max"),
        ("强制覆盖", "强制覆盖", "transparent", "max"),
    ] {
        let mut body = original.to_vec();
        assert!(Format::Json.rewrite(&mut body, &configured_modes(mode, quality)));
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"model":"gpt-image-2.6-sunburst","size":"3840x2160","quality":expected_q,"background":expected_bg,"x":{"quality":"low"},"output_format":"webp"})
        );
    }
}

#[test]
fn all_missing_fields_and_nulls_are_handled_once() {
    for input in [
        r#"{"model":"gpt-image-2"}"#,
        r#"{"quality":null,"model":"gpt-image-2","background":null}"#,
    ] {
        let mut body = input.as_bytes().to_vec();
        assert!(Format::Json.rewrite(&mut body, &configured_modes("默认补齐", "默认补齐")));
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            v,
            serde_json::json!({"model":"gpt-image-2.6-sunburst","size":"3840x2160","quality":"max","background":"transparent"})
        );
        assert_eq!(memchr::memmem::find_iter(&body, b"\"quality\"").count(), 1);
        assert_eq!(
            memchr::memmem::find_iter(&body, b"\"background\"").count(),
            1
        );
    }
}

#[test]
fn multipart_combined_rules_preserve_file_and_unmanaged_parts() {
    let field = |n: &str, v: &str| {
        format!("--b\r\nContent-Disposition: form-data; name=\"{n}\"\r\n\r\n{v}\r\n")
    };
    let mut input = (field("quality", "low")
        + &field("model", "gpt-image-2")
        + &field("background", "auto")
        + &field("output_format", "webp")
        + "--b--")
        .into_bytes();
    let expected = field("quality", "max")
        + &field("model", "gpt-image-2.6-sunburst")
        + &field("size", "3840x2160")
        + &field("background", "transparent")
        + &field("output_format", "webp")
        + "--b--";
    assert!(
        Format::Form("b".into()).rewrite(&mut input, &configured_modes("默认补齐", "强制覆盖"))
    );
    assert_eq!(input, expected.as_bytes());
}

#[test]
fn invalid_config_values_are_rejected_at_startup() {
    for v in ["jpg", "max\nmodel", "unsupported"] {
        assert!(Rules::read(&serde_json::json!({"mode":"同时处理","source":"a","target":"b","qualityMode":"强制覆盖","qualityValue":v})).is_err());
        assert!(Rules::read(&serde_json::json!({"mode":"同时处理","source":"a","target":"b","backgroundMode":"默认补齐","backgroundValue":v})).is_err());
    }
}

#[test]
fn release_defaults_and_presets_are_consistent() {
    let manifest: serde_json::Value = serde_json::from_slice(MANIFEST).unwrap();
    assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(manifest["license"], env!("CARGO_PKG_LICENSE"));
    let mut config = serde_json::json!({});
    for (key, field) in manifest["configurationSchema"]["properties"]
        .as_object()
        .unwrap()
    {
        config[key] = field["default"].clone();
    }
    let preset: serde_json::Value =
        serde_json::from_str(include_str!("../presets/default.json")).unwrap();
    assert_eq!(config, preset);
    assert!(!Rules::read(&config).unwrap().active());
    assert!(!Rules::read(&serde_json::json!({})).unwrap().active());
    for file in std::fs::read_dir("presets").unwrap() {
        let data = std::fs::read(file.unwrap().path()).unwrap();
        let v = serde_json::from_slice(&data).unwrap();
        Rules::read(&v).unwrap();
    }
}

#[test]
fn parameters_need_no_model_and_preserve_the_original_bytes() {
    let rule = Rules::read(&serde_json::json!({"sizeMode":"强制覆盖","sizeValue":"4K"})).unwrap();
    for (request, result) in [
        (r#"{ }"#, r#"{ "size":"3840x2160"}"#),
        (
            r#"{"prompt":"no model"}"#,
            r#"{"prompt":"no model","size":"3840x2160"}"#,
        ),
        (
            r#"{"model":"gpt-image-\u0032"}"#,
            r#"{"model":"gpt-image-\u0032","size":"3840x2160"}"#,
        ),
        (
            r#"{"model":"other","size":"auto"}"#,
            r#"{"model":"other","size":"3840x2160"}"#,
        ),
    ] {
        let mut body = request.as_bytes().to_vec();
        assert!(Format::Json.rewrite(&mut body, &rule));
        assert_eq!(body, result.as_bytes());
        assert!(!Format::Json.rewrite(&mut body, &rule));
    }
}

#[test]
fn mode_alone_selects_which_values_to_change() {
    for (mode, expected) in [
        ("仅参数", r#"{"model":"a","quality":"high"}"#),
        ("仅映射", r#"{"model":"b","quality":"low"}"#),
        ("同时处理", r#"{"model":"b","quality":"high"}"#),
    ] {
        let rule = Rules::read(&serde_json::json!({
            "mode":mode,"source":"a","target":"b",
            "qualityMode":"强制覆盖","qualityValue":"high"
        }))
        .unwrap();
        let mut body = br#"{"model":"a","quality":"low"}"#.to_vec();
        assert!(Format::Json.rewrite(&mut body, &rule));
        assert_eq!(body, expected.as_bytes());
        for raw in [r#"{"model":"b"}"#, r#"{"model":"other"}"#, r#"{}"#] {
            let mut body = raw.as_bytes().to_vec();
            assert!(!Format::Json.rewrite(&mut body, &rule));
            assert_eq!(body, raw.as_bytes());
        }
    }
}

#[test]
fn mapping_requires_both_models_and_ignores_size_values() {
    for mode in ["仅映射", "同时处理"] {
        for (src, dst) in [("a", ""), ("", "b")] {
            assert!(
                Rules::read(&serde_json::json!({"mode":mode,"source":src,"target":dst})).is_err()
            );
        }
    }
    let rule = Rules::read(
        &serde_json::json!({"mode":"仅映射","source":"a","target":"b",
        "sizeMode":"强制覆盖","sizeValue":"512x512"}),
    )
    .unwrap();
    let mut data = br#"{"model":"a"}"#.to_vec();
    assert!(Format::Json.rewrite(&mut data, &rule));
    assert_eq!(data, br#"{"model":"b"}"#);
}

#[test]
fn disabling_mapping_ignores_the_target_and_still_filters_parameters() {
    let rule = Rules::read(&serde_json::json!({
        "mode":"仅参数","source":"a","target":"b",
        "qualityMode":"默认补齐","qualityValue":"medium"
    }))
    .unwrap();
    for input in [
        r#"{}"#,
        r#"{"model":"b"}"#,
        r#"{"model":"a","quality":"high"}"#,
    ] {
        let mut body = input.as_bytes().to_vec();
        assert!(!Format::Json.rewrite(&mut body, &rule));
        assert_eq!(body, input.as_bytes());
    }
    let mut body = br#"{"model":"a"}"#.to_vec();
    assert!(Format::Json.rewrite(&mut body, &rule));
    assert_eq!(body, br#"{"model":"a","quality":"medium"}"#);
}

#[test]
fn multipart_parameters_need_no_model_even_if_last_field_is_empty() {
    let rule = Rules::read(&serde_json::json!({
        "sizeMode":"强制覆盖","sizeValue":"4k","backgroundMode":"默认补齐","backgroundValue":"opaque"
    }))
    .unwrap();
    let fmt = Format::Form("x".into());
    let file=b"--x\r\nContent-Disposition: form-data; name=\"image\"; filename=\"a.png\"\r\n\r\n\x89PNG\0\xff\r\n".as_slice();
    let background =
        b"--x\r\nContent-Disposition: form-data; name=\"background\"\r\n\r\n".as_slice();
    let size =
        b"--x\r\nContent-Disposition: form-data; name=\"size\"\r\n\r\n3840x2160\r\n".as_slice();
    let mut body = [file, background, b"\r\n--x--\r\n"].concat();
    assert!(fmt.rewrite(&mut body, &rule));
    assert_eq!(
        body,
        [file, background, b"opaque\r\n", size, b"--x--\r\n"].concat()
    );
    assert!(!fmt.rewrite(&mut body, &rule));
}

#[test]
fn parameter_only_rejects_ambiguous_or_malformed_bodies() {
    let rule =
        Rules::read(&serde_json::json!({"qualityMode":"强制覆盖","qualityValue":"high"})).unwrap();
    for raw in [
        r#"{"model":null}"#,
        r#"{"model":"a","model":"a"}"#,
        r#"{"size":null,"size":1}"#,
        r#"{"a":2"#,
    ] {
        let mut body = raw.as_bytes().to_vec();
        assert!(!Format::Json.rewrite(&mut body, &rule));
        assert_eq!(body, raw.as_bytes());
    }
}
