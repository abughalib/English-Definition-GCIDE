use anyhow::Result;
use dotenv::dotenv;
use regex::Regex;
use serde::{Deserialize, Serialize};
use sqlx::{Pool, Sqlite};
use std::collections::HashMap;
use std::env;
use std::fs;
use std::sync::LazyLock;

static TAG_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static WS_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static P_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<p>(.*?)</p>").unwrap());
static ENT_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<ent>(.*?)</ent>").unwrap());
static POS_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<pos>(.*?)</pos>").unwrap());
static PR_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<pr>(.*?)</pr>").unwrap());
static DEF_REGEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<def>(.*?)</def>").unwrap());

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Definition {
    pub definition: String,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Meaning {
    #[serde(rename = "partOfSpeech")]
    pub part_of_speech: Option<String>,
    pub definitions: Vec<Definition>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DictionaryEntry {
    pub word: String,
    pub phonetic: Option<String>,
    pub meanings: Vec<Meaning>,
}

const DEFAULT_DATABASE_PATH: &str = "sqlite://dictionary.db";

fn get_database_path() -> String {
    match env::var("DATABASE_URL") {
        Ok(path) => path,
        Err(_) => {
            println!("DATABASE_URL not found in .env file, returning default path");
            DEFAULT_DATABASE_PATH.to_string()
        }
    }
}

// Clean all html-like tags from string
fn clean_tags(text: &str) -> String {
    let cleaned = TAG_REGEX.replace_all(text, "");
    WS_REGEX.replace_all(&cleaned, " ").trim().to_string()
}

fn parse_gcide_file(path: &str) -> Result<Vec<DictionaryEntry>> {
    let bytes = fs::read(path)?;
    let content = String::from_utf8_lossy(&bytes);

    let mut dictionary_map: HashMap<String, DictionaryEntry> = HashMap::new();

    for cap in P_REGEX.captures_iter(&content) {
        let block = &cap[1];

        let word = if let Some(ent_match) = ENT_REGEX.captures(block) {
            clean_tags(&ent_match[1])
        } else {
            continue;
        };

        // Skip if word is empty
        if word.is_empty() {
            continue;
        }

        let mut part_of_speech = None;
        if let Some(pos_match) = POS_REGEX.captures(block) {
            let p = clean_tags(&pos_match[1]);
            part_of_speech = Some(p);
        }

        let mut phonetic = None;
        if let Some(pr_match) = PR_REGEX.captures(block) {
            let p = clean_tags(&pr_match[1]);
            phonetic = Some(p);
        }

        let mut definitions = Vec::new();
        for def_match in DEF_REGEX.captures_iter(block) {
            let d = clean_tags(&def_match[1]);
            if !d.is_empty() {
                definitions.push(Definition { definition: d });
            }
        }

        // If no definitions exist, skip
        if definitions.is_empty() {
            continue;
        }

        let meaning = Meaning {
            part_of_speech,
            definitions,
        };

        // Group by lowercase word
        let word_key = word.to_lowercase();

        let entry = dictionary_map
            .entry(word_key)
            .or_insert_with(|| DictionaryEntry {
                word: word.clone(),
                phonetic: phonetic.clone(),
                meanings: Vec::new(),
            });

        // Some entries have no phonetic originally, update if we find one
        if entry.phonetic.is_none() && phonetic.is_some() {
            entry.phonetic = phonetic;
        }

        entry.meanings.push(meaning);
    }

    Ok(dictionary_map.into_values().collect())
}

async fn setup_database(pool: &Pool<Sqlite>) -> Result<()> {
    // Setup WAL mode using a connection to apply pragmas
    sqlx::query("PRAGMA journal_mode = WAL;")
        .execute(pool)
        .await?;
    sqlx::query("PRAGMA synchronous = NORMAL;")
        .execute(pool)
        .await?;

    // Create the schema if it does not exist
    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS dictionary (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            word TEXT NOT NULL UNIQUE,
            data TEXT NOT NULL
        );
        "#,
    )
    .execute(pool)
    .await?;

    // We can ignore IF NOT EXISTS error for indexes roughly, or test it.
    let _ = sqlx::query("CREATE INDEX IF NOT EXISTS idx_word ON dictionary(word);")
        .execute(pool)
        .await;

    Ok(())
}

async fn process_file(
    path_buf: std::path::PathBuf,
    pool: Pool<Sqlite>,
    file_name: String,
) -> Result<()> {
    let path_str = path_buf.to_str().unwrap().to_string();

    // Spawn blocking IO parsing on tokio threaded pool
    let dict_entries_res = tokio::task::spawn_blocking(move || parse_gcide_file(&path_str)).await?;

    match dict_entries_res {
        Ok(dict_entries) => {
            println!(
                "Found {} entries in {}. Inserting into DB...",
                dict_entries.len(),
                file_name
            );

            // Acquire tx from pool
            let mut tx = pool.begin().await?;

            for dict_entry in dict_entries {
                let word = &dict_entry.word;
                let json_data = serde_json::to_string(&dict_entry)?;

                // Insert or Replace into DB
                let _res = sqlx::query(
                    r#"
                    INSERT INTO dictionary (word, data) 
                    VALUES (?1, ?2)
                    ON CONFLICT(word) DO UPDATE SET data = excluded.data
                    "#,
                )
                .bind(word.to_lowercase()) // using lowercase word as unique constraint ensures case insensitivity matches
                .bind(json_data)
                .execute(&mut *tx)
                .await;
            }
            tx.commit().await?;
            println!("Finished inserting {}", file_name);
        }
        Err(e) => {
            println!("Failed to parse {}: {}", file_name, e);
        }
    }

    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    dotenv().ok();

    let db_path = get_database_path();
    println!("Connecting to database: {}", db_path);

    // Default concurrent connections matching cores is generally solid
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(50)
        .connect(&format!("{}?mode=rwc", db_path))
        .await?;

    println!("Setting up database schema...");
    setup_database(&pool).await?;
    println!("Schema setup successful!");

    let gcide_folder = "assets/gcide";
    println!("Scanning GCIDE files in: {}", gcide_folder);

    let mut tasks = Vec::new();

    if let Ok(entries) = fs::read_dir(gcide_folder) {
        for entry in entries {
            if let Ok(entry) = entry {
                let path = entry.path();
                if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                    if file_name.starts_with("CIDE.") {
                        let pool_clone = pool.clone();
                        let f_name = file_name.to_string();

                        tasks.push(tokio::spawn(async move {
                            if let Err(e) = process_file(path, pool_clone, f_name.clone()).await {
                                println!("Error processing file {}: {:?}", f_name, e);
                            }
                        }));
                    }
                }
            }
        }
    } else {
        println!("Could not read directory {}", gcide_folder);
    }

    // Wait for all concurrent parsing + db processes to execute
    println!(
        "Spawned {} threaded tasks. Waiting for completion...",
        tasks.len()
    );
    futures::future::try_join_all(tasks).await?;

    pool.close().await;
    println!("Database generation completed successfully.");
    Ok(())
}
