//! `infra/selfcheck.py` — the startup diagnostics behind
//! `GET /api/health/selfcheck`.
//!
//! Five non-destructive checks, same names and Chinese wording as the Python
//! service, so the dashboard banner matches. The provider check reads the same
//! `providers` rows; keys are masked with `_mask_secret`.

use std::path::{Path, PathBuf};

use hc_core::Result;
use serde_json::{json, Value};

/// Paths the checks need; kept explicit so tests can point at a temp tree.
pub struct SelfCheckPaths {
    pub home: PathBuf,
    pub backups: PathBuf,
    /// `None` for the in-memory databases used by tests.
    pub db_file: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct Item {
    name: &'static str,
    ok: bool,
    detail: String,
}

fn mask_secret(value: Option<&str>) -> String {
    let value = value.unwrap_or("").trim();
    if value.is_empty() {
        return "未配置".to_string();
    }
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 8 {
        format!(
            "{}***",
            chars[..2.min(chars.len())].iter().collect::<String>()
        )
    } else {
        format!(
            "{}***{}",
            chars[..4].iter().collect::<String>(),
            chars[chars.len() - 4..].iter().collect::<String>()
        )
    }
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / (1024f64.powi(3))
}

fn check_database(db: &hc_db::Db) -> Item {
    match db.with(|conn| {
        conn.query_row("SELECT 1", [], |row| row.get::<_, i64>(0))
            .map_err(|err| hc_core::Error::db(err.to_string()))
    }) {
        Ok(_) => Item {
            name: "数据库",
            ok: true,
            detail: "连接正常".to_string(),
        },
        Err(err) => Item {
            name: "数据库",
            ok: false,
            detail: format!("连接失败：{err}"),
        },
    }
}

fn check_home_dir(paths: &SelfCheckPaths) -> Item {
    if paths.home.is_dir() {
        Item {
            name: "主目录",
            ok: true,
            detail: paths.home.to_string_lossy().to_string(),
        }
    } else {
        Item {
            name: "主目录",
            ok: false,
            detail: format!("目录不存在：{}", paths.home.display()),
        }
    }
}

fn check_backup_dir(paths: &SelfCheckPaths) -> Item {
    if paths.backups.is_dir() {
        let count = std::fs::read_dir(&paths.backups)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|entry| {
                        entry
                            .path()
                            .file_name()
                            .map(|name| name.to_string_lossy().ends_with(".tar.gz"))
                            .unwrap_or(false)
                    })
                    .count()
            })
            .unwrap_or(0);
        Item {
            name: "备份目录",
            ok: true,
            detail: format!("{}（{count} 个备份）", paths.backups.display()),
        }
    } else {
        Item {
            name: "备份目录",
            ok: false,
            detail: format!("目录不存在：{}", paths.backups.display()),
        }
    }
}

fn check_model_providers(db: &hc_db::Db) -> Item {
    let rows = db.with(|conn| {
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'providers'",
                [],
                |_| Ok(()),
            )
            .is_ok();
        if !exists {
            return Ok(Vec::new());
        }
        let mut stmt = conn
            .prepare("SELECT name, api_key FROM providers ORDER BY name")
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
            })
            .map_err(|err| hc_core::Error::db(err.to_string()))?
            .collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|err| hc_core::Error::db(err.to_string()))?;
        Ok(rows)
    });
    match rows {
        Ok(rows) if rows.is_empty() => Item {
            name: "模型配置",
            ok: false,
            detail: "未配置任何模型".to_string(),
        },
        Ok(rows) => {
            let described: Vec<String> = rows
                .iter()
                .map(|(name, api_key)| {
                    format!("{name}（密钥：{}）", mask_secret(api_key.as_deref()))
                })
                .collect();
            Item {
                name: "模型配置",
                ok: true,
                detail: format!("{} 个：{}", rows.len(), described.join("；")),
            }
        }
        Err(err) => Item {
            name: "模型配置",
            ok: false,
            detail: format!("读取失败：{err}"),
        },
    }
}

fn check_disk_space(paths: &SelfCheckPaths) -> Item {
    let probe = if paths.home.is_dir() {
        paths.home.clone()
    } else {
        Path::new(".").to_path_buf()
    };
    match (fs2::total_space(&probe), fs2::available_space(&probe)) {
        (Ok(total), Ok(free)) => {
            let free_gb = gb(free);
            if free_gb < 1.0 {
                Item {
                    name: "磁盘空间",
                    ok: false,
                    detail: format!("剩余 {free_gb:.1} GB，不足 1 GB"),
                }
            } else {
                Item {
                    name: "磁盘空间",
                    ok: true,
                    detail: format!("剩余 {free_gb:.1} GB（共 {:.1} GB）", gb(total)),
                }
            }
        }
        (Err(err), _) | (_, Err(err)) => Item {
            name: "磁盘空间",
            ok: false,
            detail: format!("检测失败：{err}"),
        },
    }
}

/// `StartupSelfCheck.run().to_dict()`.
pub fn run_selfcheck(paths: &SelfCheckPaths, db: &hc_db::Db) -> Result<Value> {
    let items = [
        check_database(db),
        check_home_dir(paths),
        check_backup_dir(paths),
        check_model_providers(db),
        check_disk_space(paths),
    ];
    let ok = items.iter().all(|item| item.ok);
    let passed = items.iter().filter(|item| item.ok).count();
    let failed: Vec<&str> = items
        .iter()
        .filter(|item| !item.ok)
        .map(|item| item.name)
        .collect();
    let summary = if failed.is_empty() {
        format!("启动自检通过（{passed}/{}）", items.len())
    } else {
        format!(
            "启动自检 {passed}/{} 通过，异常项：{}",
            items.len(),
            failed.join(", ")
        )
    };
    Ok(json!({
        "ok": ok,
        "items": items
            .iter()
            .map(|item| json!({"name": item.name, "ok": item.ok, "detail": item.detail}))
            .collect::<Vec<_>>(),
        "summary": summary,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_lists_the_five_checks_and_a_summary() {
        let home = std::env::temp_dir().join(format!("hc-selfcheck-{}", hc_core::ids::new_ulid()));
        let db = hc_db::Db::open_in_memory().expect("db");
        std::fs::create_dir_all(&home).expect("home");
        // Backups dir missing on purpose: that check must fail.
        let paths = SelfCheckPaths {
            home: home.clone(),
            backups: home.join("backups"),
            db_file: None,
        };
        let report = run_selfcheck(&paths, &db).expect("report");
        let items = report["items"].as_array().expect("items");
        assert_eq!(items.len(), 5);
        assert_eq!(items[0]["name"], "数据库");
        assert_eq!(items[0]["ok"], json!(true));
        assert_eq!(items[1]["name"], "主目录");
        assert_eq!(items[2]["ok"], json!(false));
        assert_eq!(items[3]["detail"], "未配置任何模型");
        assert_eq!(report["ok"], json!(false));
        assert!(report["summary"]
            .as_str()
            .expect("summary")
            .contains("备份目录"));

        std::fs::create_dir_all(home.join("backups")).expect("backups");
        let report = run_selfcheck(&paths, &db).expect("report");
        assert_eq!(report["items"][2]["ok"], json!(true));
        assert!(report["items"][2]["detail"]
            .as_str()
            .expect("detail")
            .contains("0 个备份"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn secrets_are_masked_like_python() {
        assert_eq!(mask_secret(None), "未配置");
        assert_eq!(mask_secret(Some("   ")), "未配置");
        assert_eq!(mask_secret(Some("short")), "sh***");
        assert_eq!(mask_secret(Some("sk-1234567890abcdef")), "sk-1***cdef");
    }
}
