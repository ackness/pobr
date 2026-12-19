//! 100% offline mock-server tests for `pobr debug wegame` (`leagues`, `build list`,
//! `build fetch`), `--offline` hard-blocking, PII stripping, transient retry,
//! HTTP 403/429 immediate termination, redirect rejection, and body size caps.

use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use pobr_cli::debug_cmd::wegame::{
    LEAGUE_BODY_LIMIT, WeGameBuildListOpts, WeGameEndpoints, WeGameFetchOpts, WeGameMode,
    WeGameServer, debug_wegame_build_fetch, debug_wegame_build_list, debug_wegame_leagues,
    parse_share_key,
};
use pobr_cli::error::{EXIT_BAD_REQUEST, EXIT_NETWORK_ERROR};
use pobr_cli::output::OutputFormat;
use pobr_gamedata::ResolveOptions;
use serde_json::{Value, json};

const POBR_BIN: &str = env!("CARGO_BIN_EXE_pobr");
static DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(tag: &str) -> PathBuf {
    let id = DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("pobr-cli-wegame-{tag}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

type MockResponder =
    Box<dyn Fn(&str, &str, &str) -> (u16, String, Vec<(String, String)>) + Send + Sync>;

struct MockServer {
    base_url: String,
    hits: Arc<Mutex<HashMap<String, usize>>>,
    total_hits: Arc<AtomicUsize>,
    _handle: thread::JoinHandle<()>,
}

impl MockServer {
    fn start(max_requests: usize, responder: MockResponder) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback mock server");
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(Mutex::new(HashMap::new()));
        let total_hits = Arc::new(AtomicUsize::new(0));
        let hits_bg = Arc::clone(&hits);
        let total_bg = Arc::clone(&total_hits);

        let handle = thread::spawn(move || {
            for _ in 0..max_requests {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                if let Some((method, path, body)) = read_http_request(&mut stream) {
                    total_bg.fetch_add(1, Ordering::SeqCst);
                    *hits_bg.lock().unwrap().entry(path.clone()).or_insert(0) += 1;
                    let (status, resp_body, extra_headers) = responder(&method, &path, &body);
                    write_http_response(&mut stream, status, &resp_body, &extra_headers);
                }
            }
        });

        Self {
            base_url: format!("http://127.0.0.1:{}", addr.port()),
            hits,
            total_hits,
            _handle: handle,
        }
    }

    fn endpoints(&self) -> WeGameEndpoints {
        WeGameEndpoints {
            league_url: format!("{}/poe2_leagueid", self.base_url),
            profile_api_base: format!("{}/Profile/", self.base_url),
            allow_insecure_loopback: true,
        }
    }

    fn hit_count(&self, path: &str) -> usize {
        self.hits.lock().unwrap().get(path).copied().unwrap_or(0)
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut header_end = None;
    while header_end.is_none() {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
    }
    let header_end = header_end?;
    let header_text = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = header_text.lines();
    let request_line = lines.next()?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();

    let mut content_length = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = v.trim().parse().unwrap_or(0);
        }
    }

    let mut body_bytes = buf[header_end..].to_vec();
    while body_bytes.len() < content_length {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&chunk[..n]);
    }
    body_bytes.truncate(content_length);
    Some((
        method,
        path,
        String::from_utf8_lossy(&body_bytes).into_owned(),
    ))
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    body: &str,
    extra_headers: &[(String, String)],
) {
    let reason = match status {
        200 => "OK",
        302 => "Found",
        403 => "Forbidden",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        _ => "Error",
    };
    let mut header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        header.push_str(&format!("{k}: {v}\r\n"));
    }
    header.push_str("\r\n");
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body.as_bytes());
    let _ = stream.flush();
}

#[test]
fn cli_offline_flag_blocks_all_wegame_commands_with_exit_5() {
    for args in [
        vec!["--offline", "debug", "wegame", "leagues"],
        vec!["debug", "wegame", "build", "list", "--offline"],
        vec![
            "--offline",
            "debug",
            "wegame",
            "build",
            "fetch",
            "AbCdEfGh12345678",
        ],
    ] {
        let out = Command::new(POBR_BIN)
            .args(&args)
            .output()
            .expect("run pobr");
        assert_eq!(
            out.status.code(),
            Some(i32::from(EXIT_NETWORK_ERROR)),
            "args={args:?} stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
        let err: Value = serde_json::from_str(String::from_utf8_lossy(&out.stderr).trim()).unwrap();
        assert_eq!(err["code"], "network_error");
        assert!(err["message"].as_str().unwrap().contains("--offline"));
    }

    // Invalid share URL fails with exit 2 (bad_request) before network even with --offline.
    let bad = Command::new(POBR_BIN)
        .args([
            "--offline",
            "debug",
            "wegame",
            "build",
            "fetch",
            "http://evil.example/share/abc",
        ])
        .output()
        .unwrap();
    assert_eq!(bad.status.code(), Some(i32::from(EXIT_BAD_REQUEST)));
}

#[test]
fn non_https_production_endpoint_is_rejected() {
    let insecure = WeGameEndpoints {
        league_url: "http://example.com/poe2_leagueid".to_string(),
        profile_api_base: "http://example.com/Profile/".to_string(),
        allow_insecure_loopback: false,
    };
    let err = debug_wegame_leagues(None, None, false, &insecure, OutputFormat::Auto).unwrap_err();
    assert_eq!(err.code, "network_error");
    assert_eq!(err.exit_code, EXIT_NETWORK_ERROR);
}

#[test]
fn leagues_and_paginated_build_list_emit_csv_and_strip_all_pii() {
    let leagues_payload = json!([
        {
            "league_id": "202604",
            "name_zh": "新赛季",
            "name_en": "Dawn of the Hunt",
            "serverType": "current",
            "modeType": "normal"
        },
        {
            "league_id": "202604_hc",
            "name_zh": "专家模式",
            "name_en": "HC Dawn",
            "serverType": "current",
            "modeType": "hardcore"
        },
        {
            "league_id": "perm_std",
            "name_zh": "永久标准",
            "name_en": "Standard",
            "serverType": "permanent",
            "modeType": "normal"
        }
    ])
    .to_string();

    let server = MockServer::start(
        5,
        Box::new(move |_method, path, body| {
            if path == "/poe2_leagueid" {
                return (200, leagues_payload.clone(), vec![]);
            }
            if path == "/Profile/GetRank" {
                let req: Value = serde_json::from_str(body).unwrap();
                let offset = req["offset"].as_u64().unwrap_or(0) as usize;
                let count = if offset == 0 { 9 } else { 3 };
                let items: Vec<Value> = (0..count)
                    .map(|i| {
                        let rank = offset + i + 1;
                        json!({
                            "rank": rank,
                            "account_name": format!("SECRET_ACCOUNT_{rank}"),
                            "role_id": format!("SECRET_ROLE_ID_{rank}"),
                            "role_name": format!("SECRET_ROLE_NAME_{rank}"),
                            "ascendancy_class": "Deadeye",
                            "level": 100,
                            "main_skill": "Lightning Arrow",
                            "dps": 212000 + rank,
                            "share_code": format!("ShareCodeValid12345678_{rank:02}")
                        })
                    })
                    .collect();
                return (
                    200,
                    json!({ "result": { "error_code": 0 }, "rank_list": items }).to_string(),
                    vec![],
                );
            }
            (404, "{}".to_string(), vec![])
        }),
    );

    let ep = server.endpoints();

    // 1. Leagues CSV + filtering
    let csv = debug_wegame_leagues(
        Some(WeGameServer::Current),
        Some(WeGameMode::Normal),
        false,
        &ep,
        OutputFormat::Auto,
    )
    .unwrap();
    assert!(
        csv.starts_with("league_id,name_zh,name_en,server,mode\n"),
        "{csv}"
    );
    assert!(csv.contains("202604,新赛季,Dawn of the Hunt,current,normal\n"));
    assert!(!csv.contains("perm_std"));
    assert!(!csv.contains("202604_hc"));

    // 2. Build list with auto league + pagination (limit=11 across 9 + 3 pages)
    let list_csv = debug_wegame_build_list(
        &WeGameBuildListOpts {
            league: Some("auto".to_string()),
            server: Some(WeGameServer::Current),
            mode: Some(WeGameMode::Normal),
            base_class: Some("Ranger".to_string()),
            ascendancy: Some("Deadeye".to_string()),
            limit: 11,
            offset: 0,
            offline: false,
        },
        &ep,
        OutputFormat::Auto,
    )
    .unwrap();
    let lines: Vec<&str> = list_csv.lines().collect();
    assert_eq!(lines[0], "rank,class,level,main_skill,dps,summary,url");
    assert_eq!(lines.len(), 12, "header + 11 rows:\n{list_csv}");
    assert!(lines[1].contains("Lv100 Deadeye | Lightning Arrow (212001 DPS)"));
    assert!(
        lines[1]
            .contains("https://www.wegame.com.cn/helper/poe2/#/share/ShareCodeValid12345678_01")
    );
    // STRICT PII check
    for forbidden in ["SECRET_ACCOUNT_", "SECRET_ROLE_ID_", "SECRET_ROLE_NAME_"] {
        assert!(
            !list_csv.contains(forbidden),
            "PII leaked in CSV ({forbidden}):\n{list_csv}"
        );
    }

    // 3. JSON output also contains ZERO PII
    let list_json = debug_wegame_build_list(
        &WeGameBuildListOpts {
            league: Some("202604".to_string()),
            server: None,
            mode: None,
            base_class: None,
            ascendancy: None,
            limit: 2,
            offset: 0,
            offline: false,
        },
        &ep,
        OutputFormat::JsonPretty,
    )
    .unwrap();
    for forbidden in [
        "account_name",
        "role_id",
        "role_name",
        "SECRET_ACCOUNT_",
        "SECRET_ROLE_ID_",
        "SECRET_ROLE_NAME_",
    ] {
        assert!(
            !list_json.contains(forbidden),
            "PII leaked in JSON ({forbidden}):\n{list_json}"
        );
    }
    assert_eq!(server.hit_count("/Profile/GetRank"), 3);
}

#[test]
fn fetch_performs_5_rpcs_retries_transient_8000014_strips_pii_decodes_and_calcs() {
    let equip_calls = Arc::new(AtomicUsize::new(0));
    let equip_calls_bg = Arc::clone(&equip_calls);

    let server = MockServer::start(
        6,
        Box::new(move |_method, path, _body| {
            let ok = json!({ "error_code": 0, "error_message": "" });
            match path {
                "/Profile/GetRoleInfo" => (
                    200,
                    json!({
                        "result": ok,
                        "role": {
                            "level": 90,
                            "class_name": "Deadeye",
                            "account_name": "SECRET_ACCT_SHOULD_STRIP",
                            "role_name": "SECRET_CHAR_SHOULD_STRIP",
                            "role_id": "SECRET_ID_SHOULD_STRIP"
                        }
                    })
                    .to_string(),
                    vec![],
                ),
                "/Profile/GetEquipments" => {
                    let n = equip_calls_bg.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        // First attempt triggers transient 8000014 retry (matching _worker.js)
                        return (
                            200,
                            json!({
                                "result": {
                                    "error_code": 8000014,
                                    "error_message": "WG_COMM_ERR_SEND"
                                }
                            })
                            .to_string(),
                            vec![],
                        );
                    }
                    (
                        200,
                        json!({
                            "result": ok,
                            "equipments": [{
                                "baseType": "Iron Ring",
                                "typeLine": "Iron Ring",
                                "name": "",
                                "frameType": 2,
                                "ilvl": 80,
                                "inventoryId": "Ring",
                                "explicitMods": ["+50 to maximum Life"],
                                "account_name": "ITEM_PII_LEAK",
                                "icon": "https://cdn.example/strip-me.png"
                            }]
                        })
                        .to_string(),
                        vec![],
                    )
                }
                "/Profile/GetTalentTree" => (
                    200,
                    json!({
                        "result": ok,
                        "talent_tree": {
                            "hashes": [],
                            "skill_overrides": {},
                            "specialisations": {},
                            "jewel_data": {},
                            "quest_stats": []
                        }
                    })
                    .to_string(),
                    vec![],
                ),
                "/Profile/GetJewels" => (
                    200,
                    json!({
                        "result": ok,
                        "jewel_data": "[]"
                    })
                    .to_string(),
                    vec![],
                ),
                "/Profile/GetSkills" => (
                    200,
                    json!({
                        "result": ok,
                        "skills": []
                    })
                    .to_string(),
                    vec![],
                ),
                _ => (404, "{}".to_string(), vec![]),
            }
        }),
    );

    let dir = temp_dir("fetch");
    let out_pobr = dir.join("wegame.pobr.json");
    let out_raw = dir.join("wegame.raw.json");
    let share_url = "https://www.wegame.com.cn/helper/poe2/#/share/AbCdEfGh1234567890";
    assert_eq!(parse_share_key(share_url).unwrap(), "AbCdEfGh1234567890");

    // Guardrail: `--use` without `-o/--out` fails before hitting the network.
    let bad_pin = debug_wegame_build_fetch(
        &WeGameFetchOpts {
            url_or_code: share_url.to_string(),
            out: None,
            raw_out: None,
            calc: false,
            pin: true,
            offline: false,
            resolve_opts: ResolveOptions::default(),
            lang: None,
        },
        &server.endpoints(),
        OutputFormat::JsonPretty,
    )
    .unwrap_err();
    assert_eq!(bad_pin.code, "bad_request");
    assert_eq!(server.hit_count("/Profile/GetRoleInfo"), 0);

    let output = debug_wegame_build_fetch(
        &WeGameFetchOpts {
            url_or_code: share_url.to_string(),
            out: Some(out_pobr.clone()),
            raw_out: Some(out_raw.clone()),
            calc: true,
            pin: false,
            offline: false,
            resolve_opts: ResolveOptions::default(),
            lang: None,
        },
        &server.endpoints(),
        OutputFormat::JsonPretty,
    )
    .unwrap();

    // Verify GetEquipments was retried once after 8000014.
    assert_eq!(equip_calls.load(Ordering::SeqCst), 2);
    assert_eq!(server.hit_count("/Profile/GetRoleInfo"), 1);

    let report: Value = serde_json::from_str(&output).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["character"]["level"], 90);
    assert!(report["calc"]["life"].as_f64().unwrap() > 0.0);

    // Verify stripped raw WeGame JSON has zero PII and follows itemFields allowlist.
    let raw_saved = fs::read_to_string(&out_raw).unwrap();
    for forbidden in [
        "SECRET_ACCT_SHOULD_STRIP",
        "SECRET_CHAR_SHOULD_STRIP",
        "SECRET_ID_SHOULD_STRIP",
        "ITEM_PII_LEAK",
        "strip-me.png",
    ] {
        assert!(
            !raw_saved.contains(forbidden),
            "raw file leaked {forbidden}"
        );
    }
    let raw_val: Value = serde_json::from_str(&raw_saved).unwrap();
    assert_eq!(raw_val["format"], "wegame");
    assert_eq!(raw_val["version"], 1);
    assert_eq!(raw_val["role"]["level"], 90);
    assert!(raw_val["role"].get("account_name").is_none());

    // Verify saved .pobr.json is valid SavedSession v1.
    let saved_pobr: Value = serde_json::from_str(&fs::read_to_string(&out_pobr).unwrap()).unwrap();
    assert_eq!(saved_pobr["version"], 1);
    assert_eq!(saved_pobr["state"]["character"]["level"], 90);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn http_403_and_429_stop_immediately_without_retry() {
    for status in [403u16, 429u16] {
        let server = MockServer::start(
            1,
            Box::new(move |_method, _path, _body| {
                (status, r#"{"error":"blocked"}"#.to_string(), vec![])
            }),
        );
        let ep = server.endpoints();
        let err = debug_wegame_leagues(None, None, false, &ep, OutputFormat::Auto).unwrap_err();
        assert_eq!(err.code, "network_error");
        assert_eq!(err.exit_code, EXIT_NETWORK_ERROR);
        assert!(err.message.contains(&status.to_string()), "{}", err.message);
        assert_eq!(
            server.total_hits.load(Ordering::SeqCst),
            1,
            "HTTP {status} must stop immediately with 0 retries"
        );
    }
}

#[test]
fn redirect_302_and_oversized_response_are_rejected() {
    // 302 redirect rejected immediately
    let redir_server = MockServer::start(
        1,
        Box::new(|_m, _p, _b| {
            (
                302,
                String::new(),
                vec![("Location".to_string(), "https://evil.example/".to_string())],
            )
        }),
    );
    let err = debug_wegame_leagues(
        None,
        None,
        false,
        &redir_server.endpoints(),
        OutputFormat::Auto,
    )
    .unwrap_err();
    assert_eq!(err.code, "network_error");
    assert!(err.message.contains("redirect"), "{}", err.message);

    // Oversized league body (> 512 KiB) rejected
    let big_body = "a".repeat(LEAGUE_BODY_LIMIT + 1024);
    let big_server = MockServer::start(
        1,
        Box::new(move |_m, _p, _b| (200, big_body.clone(), vec![])),
    );
    let err = debug_wegame_leagues(
        None,
        None,
        false,
        &big_server.endpoints(),
        OutputFormat::Auto,
    )
    .unwrap_err();
    assert_eq!(err.code, "network_error");
    assert!(err.message.contains("limit"), "{}", err.message);
}

#[test]
fn endpoint_validation_rejects_userinfo_and_bad_ports_and_getrank_fails_closed() {
    use pobr_cli::debug_cmd::validate_endpoint_url;
    use pobr_cli::debug_cmd::wegame::{
        WeGameBuildListOpts, WeGameMode, WeGameServer, debug_wegame_build_list,
    };

    // #6: Reject `@` userinfo bypass, invalid ports, and non-loopback HTTP.
    for bad in [
        "http://127.0.0.1@evil.example/api",
        "http://localhost@evil.example:80/api",
        "https://user:pass@www.wegame.com.cn/api",
        "http://127.0.0.1:99999/api",
        "http://127.0.0.1:0/api",
        "http://example.com/api",
    ] {
        let err = validate_endpoint_url(bad, true).unwrap_err();
        assert_eq!(err.code, "network_error", "should reject {bad}");
    }
    assert!(validate_endpoint_url("http://127.0.0.1:8080/api", true).is_ok());
    assert!(validate_endpoint_url("https://www.wegame.com.cn/api", false).is_ok());

    // #25g: GetRank response missing `result` object must fail closed.
    let bad_rank_server = MockServer::start(
        1,
        Box::new(|_m, _p, _b| (200, r#"{"rank_list":[]}"#.to_string(), vec![])),
    );
    let err = debug_wegame_build_list(
        &WeGameBuildListOpts {
            league: Some("l1".to_string()),
            server: None,
            mode: None,
            base_class: None,
            ascendancy: None,
            limit: 5,
            offset: 0,
            offline: false,
        },
        &bad_rank_server.endpoints(),
        OutputFormat::Auto,
    )
    .unwrap_err();
    assert_eq!(err.code, "network_error");
    assert!(err.message.contains("result"), "{}", err.message);

    // #25g: Explicit `--server` / `--mode` that matches no league must fail instead of falling
    // back to `leagues[0]`.
    let leagues_server = MockServer::start(
        1,
        Box::new(|_m, _p, _b| {
            (
                200,
                r#"[{"league_id":"l1","name_zh":"测试","name_en":"Test","server":"current","mode":"normal"}]"#.to_string(),
                vec![],
            )
        }),
    );
    let miss = debug_wegame_build_list(
        &WeGameBuildListOpts {
            league: None,
            server: Some(WeGameServer::Permanent),
            mode: Some(WeGameMode::HardcoreSsf),
            base_class: None,
            ascendancy: None,
            limit: 5,
            offset: 0,
            offline: false,
        },
        &leagues_server.endpoints(),
        OutputFormat::Auto,
    )
    .unwrap_err();
    assert_eq!(miss.code, "network_error");
}

#[test]
fn real_wegame_league_and_rank_schema_parses_and_strips_pii() {
    let leagues_payload = json!({
        "list": [
            {
                "iLeagueID": "1152921504606849985",
                "LeagueNameEN": "Conquerors of Wraeclast",
                "LeagueNameCHS": "瓦尔克拉斯征服者",
                "serverType": "current",
                "modeType": "normal"
            }
        ]
    })
    .to_string();

    let server = MockServer::start(
        3,
        Box::new(move |_method, path, _body| {
            if path == "/poe2_leagueid" {
                return (200, leagues_payload.clone(), vec![]);
            }
            if path == "/Profile/GetRank" {
                return (
                    200,
                    json!({
                        "result": { "error_code": 0, "error_message": "success" },
                        "entries": [
                            {
                                "rank": 1,
                                "account_name": "SENSITIVE_ACC",
                                "role_id": "SENSITIVE_RID",
                                "role_name": "SENSITIVE_RNAME",
                                "role_class_name": "Acolyte of Chayula",
                                "level": 100,
                                "share_code": "AbCdEfGh12345678_-IjKlMnOpQrStUvWxYz0123456789abcdefghijKLMN",
                                "skills": [
                                    { "name": "flame_wall", "total_dps": "6468" },
                                    { "name": "spark", "total_dps": "212069" }
                                ]
                            }
                        ],
                        "offset": 1,
                        "has_next": 0
                    })
                    .to_string(),
                    vec![],
                );
            }
            (404, "{}".to_string(), vec![])
        }),
    );

    let ep = server.endpoints();
    let leagues_csv = debug_wegame_leagues(
        Some(WeGameServer::Current),
        Some(WeGameMode::Normal),
        false,
        &ep,
        OutputFormat::Auto,
    )
    .unwrap();
    assert!(
        leagues_csv.contains(
            "1152921504606849985,瓦尔克拉斯征服者,Conquerors of Wraeclast,current,normal"
        ),
        "{leagues_csv}"
    );

    let list_csv = debug_wegame_build_list(
        &WeGameBuildListOpts {
            league: Some("auto".to_string()),
            server: Some(WeGameServer::Current),
            mode: Some(WeGameMode::Normal),
            base_class: None,
            ascendancy: None,
            limit: 5,
            offset: 0,
            offline: false,
        },
        &ep,
        OutputFormat::Auto,
    )
    .unwrap();
    assert!(
        list_csv.contains("1,Acolyte of Chayula,100,spark,212069,"),
        "{list_csv}"
    );
    assert!(list_csv.contains("Lv100 Acolyte of Chayula | spark (212069 DPS)"));
    for pii in ["SENSITIVE_ACC", "SENSITIVE_RID", "SENSITIVE_RNAME"] {
        assert!(!list_csv.contains(pii), "PII leaked: {pii}");
    }
}
