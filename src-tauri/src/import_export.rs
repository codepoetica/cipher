use crate::vault::Entry;
use crate::vault::CustomField;

/// F20：单次导入最大行数（防御超长文件耗尽内存）
const MAX_CSV_ROWS: usize = 100_000;

/// 公式注入防护：以 `= + - @` 及 `\t \r 空格` 前缀（V03：Tab/CR/空格 前缀同样被
/// 表格软件当公式触发，部分工具在解析前 trim，加 `'` 前缀整体规避）开头的单元格加 `'` 前缀。
fn escape_formula(s: &str) -> String {
    let first = s.chars().next();
    if matches!(
        first,
        Some('=') | Some('+') | Some('-') | Some('@') | Some('\t') | Some('\r') | Some(' ')
    ) {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

pub fn export_csv(entries: &[Entry]) -> Result<String, csv::Error> {
    let mut wtr = csv::WriterBuilder::new()
        .has_headers(false)
        .from_writer(Vec::new());
    wtr.write_record(["title", "username", "password", "url", "notes", "category"])?;
    for e in entries {
        wtr.write_record([
            &escape_formula(&e.title),
            &escape_formula(&e.username),
            &escape_formula(&e.password),
            &escape_formula(&e.url),
            &escape_formula(&e.notes),
            &escape_formula(&e.categories.join(";")),
        ])?;
    }
    let bytes = wtr.into_inner().map_err(|e| e.into_error())?;
    Ok(String::from_utf8(bytes).unwrap())
}

pub fn import_csv(text: &str) -> Vec<Entry> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = rdr
        .headers()
        .ok()
        .map(|h| h.iter().map(|s| s.to_lowercase().trim().to_string()).collect())
        .unwrap_or_default();
    // 按别名识别列：兼容 Chrome / 1Password / Bitwarden / LastPass / KeePass 常见表头
    let col = |aliases: &[&str]| headers.iter().position(|h| aliases.contains(&h.as_str()));
    let title_col = col(&["title", "name", "account name", "account"]);
    let username_col = col(&["username", "login_username", "login name", "user", "login"]);
    let password_col = col(&["password", "login_password", "pass", "passwd"]);
    let url_col = col(&["url", "login_uri", "website", "web site", "uri"]);
    let notes_col = col(&["notes", "note", "extra", "comments", "comment", "description"]);
    let category_col = col(&["category", "grouping", "folder", "group", "tags", "label"]);
    // 一个别名都认不出时按位置解析（title,username,password,url,notes,category）
    let positional =
        title_col.is_none() && username_col.is_none() && password_col.is_none();

    let mut out = Vec::new();
    for record in rdr.records().flatten().take(MAX_CSV_ROWS) {
        let get = |i: usize| record.get(i).unwrap_or("").to_string();
        let mut e = if positional {
            Entry::new(get(0), get(1), get(2), get(3), get(4), get(5), None)
        } else {
            Entry::new(
                title_col.map_or(String::new(), |i| get(i)),
                username_col.map_or(String::new(), |i| get(i)),
                password_col.map_or(String::new(), |i| get(i)),
                url_col.map_or(String::new(), |i| get(i)),
                notes_col.map_or(String::new(), |i| get(i)),
                category_col.map_or(String::new(), |i| get(i)),
                None,
            )
        };
        // 多分类：category 列按 ; 拆分（去空白、去空项），并同步遗留 category 字段为首分类
        e.categories = e
            .category
            .split(';')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        e.categories.dedup();
        e.sync_category_legacy();
        if e.title.is_empty() && e.password.is_empty() {
            continue;
        }
        out.push(e);
    }
    out
}

/// Bitwarden / 1Password / Cipher 自家导出 JSON 的统一解析入口。
/// 识别优先级：items[].login → Bitwarden；items[].fields[].purpose → 1Password；entries[] → 自家。
pub fn import_json(text: &str) -> Result<Vec<Entry>, String> {
    let v: serde_json::Value =
        serde_json::from_str(text).map_err(|e| format!("JSON 解析失败：{e}"))?;

    // Cipher 自家：顶层 entries 数组平铺（export_json 的直接反序列化）
    if let Some(arr) = v.get("entries").and_then(|x| x.as_array()) {
        let entries: Vec<Entry> = serde_json::from_value(serde_json::Value::Array(arr.clone()))
            .map_err(|e| format!("Cipher 备份 JSON 解析失败：{e}"))?;
        return Ok(entries);
    }

    let items = v
        .get("items")
        .and_then(|x| x.as_array())
        .ok_or("无法识别的 JSON 格式（缺 items/entries 数组）")?;

    // Bitwarden：items[].login 存在
    if items.iter().any(|it| it.get("login").is_some()) {
        return Ok(import_bitwarden_json(&v));
    }
    // 1Password：items[].fields[].purpose 存在（且无 login）
    if items.iter().any(|it| {
        it.get("fields")
            .and_then(|f| f.as_array())
            .map_or(false, |f| f.iter().any(|x| x.get("purpose").is_some()))
    }) {
        return Ok(import_1password_json(items));
    }
    Err("无法识别的 JSON 格式（非 Bitwarden / 1Password / Cipher 导出）".into())
}

/// Bitwarden 导出（encrypted=false 的 JSON）：folders[] 映射 folderId → 分类名。
fn import_bitwarden_json(root: &serde_json::Value) -> Vec<Entry> {
    let folders: std::collections::HashMap<String, String> = root
        .get("folders")
        .and_then(|f| f.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| {
                    let id = x.get("id").and_then(|i| i.as_str())?;
                    let name = x.get("name").and_then(|n| n.as_str()).unwrap_or("");
                    Some((id.to_string(), name.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    let items = root
        .get("items")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for it in &items {
        let login = it.get("login").cloned().unwrap_or(serde_json::Value::Null);
        let title = it.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let username = login.get("username").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let password = login.get("password").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let url = login
            .get("uris")
            .and_then(|u| u.as_array())
            .and_then(|arr| arr.first())
            .and_then(|x| x.get("uri"))
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string();
        let notes = it.get("notes").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let folder_id = it.get("folderId").and_then(|x| x.as_str()).unwrap_or("");
        let category = folders.get(folder_id).cloned().unwrap_or_default();
        let mut e = Entry::new(title, username, password, url, notes, category.clone(), None);
        if !category.is_empty() {
            e.categories = vec![category];
            e.sync_category_legacy();
        }
        if e.title.is_empty() && e.password.is_empty() {
            continue;
        }
        out.push(e);
    }
    out
}

/// 1Password 导出 JSON：fields[].purpose 映射主字段，其余归自定义字段。
fn import_1password_json(items: &[serde_json::Value]) -> Vec<Entry> {
    let mut out = Vec::new();
    for it in items {
        let title = it.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let mut username = String::new();
        let mut password = String::new();
        let mut url = String::new();
        let mut notes = String::new();
        let mut custom: Vec<CustomField> = Vec::new();
        if let Some(fields) = it.get("fields").and_then(|f| f.as_array()) {
            for f in fields {
                let purpose = f.get("purpose").and_then(|x| x.as_str()).unwrap_or("");
                let value = f.get("value").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let label = f.get("label").and_then(|x| x.as_str()).unwrap_or("").to_string();
                match purpose {
                    "USERNAME" => username = value,
                    "PASSWORD" => password = value,
                    "URL" => url = value,
                    "NOTES" => notes = value,
                    _ => {
                        if !label.is_empty() {
                            custom.push(CustomField {
                                label,
                                value,
                                field_type: "text".into(),
                            });
                        }
                    }
                }
            }
        }
        if notes.is_empty() {
            notes = it.get("notesPlain").and_then(|x| x.as_str()).unwrap_or("").to_string();
        }
        let mut e = Entry::new(title, username, password, url, notes, String::new(), None);
        e.custom_fields = custom;
        if e.title.is_empty() && e.password.is_empty() {
            continue;
        }
        out.push(e);
    }
    out
}

pub fn export_json(entries: &[Entry]) -> String {
    serde_json::to_string_pretty(entries).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(title: &str, username: &str, url: &str, category: &str) -> Entry {
        Entry::new(
            title.to_string(),
            username.to_string(),
            "pw".to_string(),
            url.to_string(),
            "".to_string(),
            category.to_string(),
            None,
        )
    }

    #[test]
    fn csv_roundtrip() {
        let entries = vec![
            make_entry("GitHub", "me", "https://github.com", "工作"),
            make_entry("银行", "u", "https://bank.com", "财务"),
        ];
        let csv = export_csv(&entries).unwrap();
        let imported = import_csv(&csv);
        assert_eq!(imported.len(), 2);
        assert_eq!(imported[0].title, "GitHub");
        assert_eq!(imported[0].username, "me");
        assert_eq!(imported[0].categories, vec!["工作".to_string()]);
        assert_eq!(imported[1].password, "pw");
    }

    #[test]
    fn import_skips_malformed_rows() {
        let csv = "title,username,password,url,notes,category\n\
                   GitHub,me,pw,https://g.com,,工作\n\
                   badrow\n\
                   ,,,,\n";
        let imported = import_csv(csv);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].title, "GitHub");
    }

    #[test]
    fn import_chrome_csv() {
        let csv = "name,url,username,password,note\n\
                   GitHub,https://github.com,me,mypw,some notes\n\
                   Bank,https://bank.com,u,secret,\n";
        let imported = import_csv(csv);
        assert_eq!(imported.len(), 2);
        assert_eq!(imported[0].title, "GitHub");
        assert_eq!(imported[0].username, "me");
        assert_eq!(imported[0].password, "mypw");
        assert_eq!(imported[0].url, "https://github.com");
        assert_eq!(imported[0].notes, "some notes");
        assert_eq!(imported[0].categories, Vec::<String>::new());
        assert_eq!(imported[1].title, "Bank");
    }

    #[test]
    fn import_1password_csv() {
        let csv = "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\n\
                   GitHub,https://github.com,me,mypw,,false,false,工作,some notes\n";
        let imported = import_csv(csv);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].title, "GitHub");
        assert_eq!(imported[0].username, "me");
        assert_eq!(imported[0].password, "mypw");
        assert_eq!(imported[0].url, "https://github.com");
        assert_eq!(imported[0].categories, vec!["工作".to_string()]);
        assert_eq!(imported[0].notes, "some notes");
    }

    #[test]
    fn import_bitwarden_csv() {
        let csv = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                   工作,0,login,GitHub,,,0,https://github.com,me,mypw,\n";
        let imported = import_csv(csv);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].title, "GitHub");
        assert_eq!(imported[0].username, "me");
        assert_eq!(imported[0].password, "mypw");
        assert_eq!(imported[0].url, "https://github.com");
        assert_eq!(imported[0].categories, vec!["工作".to_string()]);
    }

    #[test]
    fn import_lastpass_csv() {
        let csv = "url,username,password,extra,name,grouping,fav\n\
                   https://github.com,me,mypw,,GitHub,财务,0\n";
        let imported = import_csv(csv);
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].title, "GitHub");
        assert_eq!(imported[0].username, "me");
        assert_eq!(imported[0].password, "mypw");
        assert_eq!(imported[0].url, "https://github.com");
        assert_eq!(imported[0].categories, vec!["财务".to_string()]);
    }

    #[test]
    fn export_import_multi_categories_semicolon() {
        let mut e = make_entry("A", "u", "https://a.com", "工作");
        e.categories = vec!["工作".into(), "财务".into()];
        let csv = export_csv(&[e.clone()]).unwrap();
        assert!(csv.contains("工作;财务"));
        let imported = import_csv(&csv);
        assert_eq!(imported[0].categories, vec!["工作".to_string(), "财务".to_string()]);
    }

    #[test]
    fn json_roundtrip() {
        let entries = vec![make_entry("GitHub", "me", "https://g.com", "工作")];
        let json = export_json(&entries);
        let parsed: Vec<Entry> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].title, "GitHub");
    }

    #[test]
    fn import_caps_row_count() {
        // 100_000 行构造 + 解析，验证不超出上限
        let mut csv = String::from("title,username,password,url,notes,category\n");
        for i in 0..100_001 {
            csv.push_str(&format!("Title{i},u,pw,https://x.com,,\n"));
        }
        let imported = import_csv(&csv);
        assert!(imported.len() <= MAX_CSV_ROWS);
    }

    #[test]
    fn export_escapes_formula_cells() {
        let mut e = make_entry("=1+1", "=cmd()", "https://x.com", "工作");
        e.notes = "-2+3".into();
        e.categories = vec!["@hidden".into()];
        let csv = export_csv(&[e]).unwrap();
        assert!(csv.contains("'=1+1"));
        assert!(csv.contains("'=cmd()"));
        assert!(csv.contains("'-2+3"));
        assert!(csv.contains("'@hidden"));
        // 正常值不加前缀
        let csv2 = export_csv(&[make_entry("GitHub", "me", "https://g.com", "工作")]).unwrap();
        assert!(!csv2.contains("'GitHub"));
    }

    #[test]
    fn escape_formula_covers_whitespace_variants() {
        // \t/\r/空格 前缀同样可触发公式注入（Tab/CR 前缀绕过部分表格软件，空格换行变体）
        assert_eq!(escape_formula("\t=1+1"), "'\t=1+1");
        assert_eq!(escape_formula("\r=cmd"), "'\r=cmd");
        assert_eq!(escape_formula(" =x"), "' =x");
        // 原有语义不回退
        assert_eq!(escape_formula("=SUM(A1)"), "'=SUM(A1)");
        assert_eq!(escape_formula("normal"), "normal");
    }

    #[test]
    fn json_bitwarden() {
        let text = r#"{"encrypted":false,"folders":[{"id":"f1","name":"工作"}],"items":[
          {"type":1,"name":"GitHub","login":{"username":"alice","password":"pw1","uris":[{"uri":"https://github.com/login"}]},"notes":"note1","folderId":"f1"}
        ]}"#;
        let es = import_json(text).unwrap();
        assert_eq!(es.len(), 1);
        assert_eq!(es[0].title, "GitHub");
        assert_eq!(es[0].username, "alice");
        assert_eq!(es[0].password, "pw1");
        assert_eq!(es[0].url, "https://github.com/login");
        assert_eq!(es[0].notes, "note1");
        assert_eq!(es[0].category, "工作");
    }

    #[test]
    fn json_1password() {
        let text = r#"{"items":[{"title":"Amazon","fields":[
          {"label":"username","purpose":"USERNAME","value":"bob"},
          {"label":"password","purpose":"PASSWORD","value":"pw2"},
          {"label":"website","purpose":"URL","value":"https://amazon.com"},
          {"label":"备注","value":"note2"}
        ]}]}"#;
        let es = import_json(text).unwrap();
        assert_eq!(es.len(), 1);
        assert_eq!(es[0].title, "Amazon");
        assert_eq!(es[0].username, "bob");
        assert_eq!(es[0].password, "pw2");
        assert_eq!(es[0].url, "https://amazon.com");
        assert_eq!(es[0].custom_fields.len(), 1);
        assert_eq!(es[0].custom_fields[0].label, "备注");
        assert_eq!(es[0].custom_fields[0].value, "note2");
    }

    #[test]
    fn json_cipher_self() {
        let mut e = make_entry("自家", "u", "https://x.com", "");
        e.password = "pw3".into();
        let text = format!(r#"{{"entries":[{}]}}"#, serde_json::to_string(&e).unwrap());
        let es = import_json(&text).unwrap();
        assert_eq!(es.len(), 1);
        assert_eq!(es[0].title, "自家");
        assert_eq!(es[0].password, "pw3");
    }

    #[test]
    fn json_unrecognized() {
        assert!(import_json(r#"{"foo":1}"#).is_err());
        assert!(import_json(r#"{"items":[{"name":"x"}]}"#).is_err());
    }
}
