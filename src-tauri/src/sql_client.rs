//! A small Postgres client for the SQL tool: connect, browse tables, run queries and
//! apply edits made in the table grid.
//!
//! Each session holds two connections, so that a transaction left open in the query
//! editor can't be committed or rolled back by something done in the table grid.
//! Values travel as text in both directions, which lets every column type be shown and
//! edited the same way, with Postgres doing the conversions.

use futures_util::future::try_join;
use futures_util::{pin_mut, TryStreamExt};
use native_tls::TlsConnector;
use postgres_native_tls::MakeTlsConnector;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::State;
use tokio_postgres::config::SslMode;
use tokio_postgres::error::ErrorPosition;
use tokio_postgres::types::ToSql;
use tokio_postgres::{CancelToken, Client, Config, SimpleQueryMessage};

const KEYRING_SERVICE: &str = "dev-toolkit-sql";
/// Rows kept from one statement in the query editor. The grid has to draw all of them.
const QUERY_ROW_LIMIT: usize = 1000;
const GRID_PAGE_LIMIT: i64 = 1000;

struct Session {
    query: Client,
    browse: Client,
    cancel: CancelToken,
    tls: MakeTlsConnector,
}

#[derive(Default)]
pub struct SqlState {
    sessions: tokio::sync::Mutex<HashMap<String, Arc<Session>>>,
}

impl SqlState {
    async fn session(&self, id: &str) -> Result<Arc<Session>, String> {
        self.sessions
            .lock()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| "This connection has been closed.".to_string())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectArgs {
    connection_id: String,
    host: String,
    port: u16,
    database: String,
    user: String,
    /// When left out, the saved password is used, if there is one.
    password: Option<String>,
    require_ssl: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatementResult {
    /// None for a statement that returns no rows, such as UPDATE.
    columns: Option<Vec<String>>,
    rows: Vec<Vec<Option<String>>>,
    affected: u64,
    truncated: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryOutcome {
    results: Vec<StatementResult>,
    elapsed_ms: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TableEntry {
    schema: String,
    name: String,
    /// "table", "view", "materialized view" or "foreign table"
    kind: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    name: String,
    data_type: String,
    nullable: bool,
    default_value: Option<String>,
    primary_key: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowUpdate {
    key: HashMap<String, Option<String>>,
    set: HashMap<String, Option<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableChanges {
    updates: Vec<RowUpdate>,
    inserts: Vec<HashMap<String, Option<String>>>,
    deletes: Vec<HashMap<String, Option<String>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RowOrder {
    column: String,
    descending: bool,
}

fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

fn table_name(schema: &str, table: &str) -> String {
    format!("{}.{}", quote_ident(schema), quote_ident(table))
}

/// The line of `sql` holding a character position counted from 1, as Postgres reports it.
fn line_of_position(sql: &str, position: u32) -> usize {
    let before = (position as usize).saturating_sub(1);
    sql.chars().take(before).filter(|c| *c == '\n').count() + 1
}

/// What Postgres said, in full, or else what went wrong getting to it.
fn describe_error(e: &tokio_postgres::Error, sql: Option<&str>) -> String {
    let Some(db) = e.as_db_error() else {
        // The useful part, such as "connection refused", is further down the chain.
        let mut text = e.to_string();
        let mut source = std::error::Error::source(e);
        while let Some(cause) = source {
            text.push_str(&format!(": {cause}"));
            source = cause.source();
        }
        return text;
    };
    let mut text = db.message().to_string();
    if let (Some(sql), Some(ErrorPosition::Original(position))) = (sql, db.position()) {
        text.push_str(&format!(" (line {})", line_of_position(sql, *position)));
    }
    if let Some(detail) = db.detail() {
        text.push_str(&format!("\n{detail}"));
    }
    if let Some(hint) = db.hint() {
        text.push_str(&format!("\nHint: {hint}"));
    }
    text
}

fn saved_password(connection_id: &str) -> Option<String> {
    keyring::Entry::new(KEYRING_SERVICE, connection_id)
        .ok()?
        .get_password()
        .ok()
}

async fn open_client(args: &ConnectArgs) -> Result<(Client, MakeTlsConnector), String> {
    // Like Postgres' own "prefer" and "require" modes, these encrypt the connection
    // without checking who the certificate belongs to.
    let tls = TlsConnector::builder()
        .danger_accept_invalid_certs(true)
        .danger_accept_invalid_hostnames(true)
        .build()
        .map_err(|e| e.to_string())?;
    let tls = MakeTlsConnector::new(tls);

    let mut config = Config::new();
    config
        .host(&args.host)
        .port(args.port)
        .dbname(&args.database)
        .user(&args.user)
        .application_name("Dev Toolkit")
        .connect_timeout(Duration::from_secs(10))
        .ssl_mode(if args.require_ssl { SslMode::Require } else { SslMode::Prefer });
    let password = args.password.clone().or_else(|| saved_password(&args.connection_id));
    if let Some(password) = password {
        config.password(password);
    }

    let (client, connection) = config
        .connect(tls.clone())
        .await
        .map_err(|e| describe_error(&e, None))?;
    tauri::async_runtime::spawn(async move {
        if let Err(e) = connection.await {
            log::warn!("SQL connection ended: {e}");
        }
    });
    Ok((client, tls))
}

async fn run_statements(client: &Client, sql: &str, row_limit: usize) -> Result<Vec<StatementResult>, String> {
    let describe = |e: tokio_postgres::Error| describe_error(&e, Some(sql));
    let stream = client.simple_query_raw(sql).await.map_err(describe)?;
    pin_mut!(stream);

    let mut results = Vec::new();
    let mut columns: Option<Vec<String>> = None;
    let mut rows = Vec::new();
    let mut truncated = false;
    while let Some(message) = stream.try_next().await.map_err(describe)? {
        match message {
            SimpleQueryMessage::RowDescription(described) => {
                columns = Some(described.iter().map(|c| c.name().to_string()).collect());
            }
            SimpleQueryMessage::Row(row) => {
                if rows.len() < row_limit {
                    rows.push((0..row.len()).map(|i| row.get(i).map(str::to_string)).collect());
                } else {
                    truncated = true;
                }
            }
            SimpleQueryMessage::CommandComplete(affected) => {
                results.push(StatementResult {
                    columns: columns.take(),
                    rows: std::mem::take(&mut rows),
                    affected,
                    truncated,
                });
                truncated = false;
            }
            _ => {}
        }
    }
    Ok(results)
}

async fn read_columns(client: &Client, schema: &str, table: &str) -> Result<Vec<ColumnInfo>, String> {
    let rows = client
        .query(
            "SELECT a.attname::text,
                    format_type(a.atttypid, a.atttypmod),
                    NOT a.attnotnull,
                    pg_get_expr(d.adbin, d.adrelid),
                    COALESCE(a.attnum = ANY(i.indkey::int2[]), false)
             FROM pg_attribute a
             JOIN pg_class c ON c.oid = a.attrelid
             JOIN pg_namespace n ON n.oid = c.relnamespace
             LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum
             LEFT JOIN pg_index i ON i.indrelid = c.oid AND i.indisprimary
             WHERE n.nspname = $1::text AND c.relname = $2::text
               AND a.attnum > 0 AND NOT a.attisdropped
             ORDER BY a.attnum",
            &[&schema, &table],
        )
        .await
        .map_err(|e| describe_error(&e, None))?;
    Ok(rows
        .iter()
        .map(|r| ColumnInfo {
            name: r.get(0),
            data_type: r.get(1),
            nullable: r.get(2),
            default_value: r.get(3),
            primary_key: r.get(4),
        })
        .collect())
}

/// `"id" = $3::text::integer AND ...`, with the values to bind added to `params`.
fn key_condition(
    key: &HashMap<String, Option<String>>,
    columns: &[ColumnInfo],
    params: &mut Vec<Option<String>>,
) -> Result<String, String> {
    let primary: Vec<&ColumnInfo> = columns.iter().filter(|c| c.primary_key).collect();
    if primary.is_empty() {
        return Err("This table has no primary key, so its rows can't be told apart.".into());
    }
    let mut parts = Vec::new();
    for column in primary {
        let value = key
            .get(&column.name)
            .cloned()
            .flatten()
            .ok_or_else(|| format!("Missing the value of key column {}.", column.name))?;
        params.push(Some(value));
        parts.push(format!(
            "{} = ${}::text::{}",
            quote_ident(&column.name),
            params.len(),
            column.data_type
        ));
    }
    Ok(parts.join(" AND "))
}

fn find_column<'a>(columns: &'a [ColumnInfo], name: &str) -> Result<&'a ColumnInfo, String> {
    columns
        .iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("This table has no column called {name}."))
}

async fn execute(client: &Client, sql: &str, params: &[Option<String>]) -> Result<u64, String> {
    let bound: Vec<&(dyn ToSql + Sync)> = params.iter().map(|p| p as &(dyn ToSql + Sync)).collect();
    client.execute(sql, &bound).await.map_err(|e| describe_error(&e, None))
}

/// A key should find exactly one row. If it doesn't, someone else got there first.
fn one_row(count: u64) -> Result<(), String> {
    if count == 1 {
        Ok(())
    } else {
        Err("A row has changed or gone since this page was loaded. Refresh and try again.".into())
    }
}

async fn apply_in_transaction(
    client: &Client,
    schema: &str,
    table: &str,
    columns: &[ColumnInfo],
    changes: &TableChanges,
) -> Result<(), String> {
    let name = table_name(schema, table);
    // A transaction left open in the query editor may hold these rows. Better an error
    // than a grid that hangs waiting for it.
    client
        .batch_execute("SET LOCAL lock_timeout = '5s'")
        .await
        .map_err(|e| describe_error(&e, None))?;

    for key in &changes.deletes {
        let mut params = Vec::new();
        let condition = key_condition(key, columns, &mut params)?;
        one_row(execute(client, &format!("DELETE FROM {name} WHERE {condition}"), &params).await?)?;
    }

    for update in &changes.updates {
        let mut params = Vec::new();
        let mut sets = Vec::new();
        for (column, value) in &update.set {
            let info = find_column(columns, column)?;
            params.push(value.clone());
            sets.push(format!(
                "{} = ${}::text::{}",
                quote_ident(column),
                params.len(),
                info.data_type
            ));
        }
        let condition = key_condition(&update.key, columns, &mut params)?;
        let sql = format!("UPDATE {name} SET {} WHERE {condition}", sets.join(", "));
        one_row(execute(client, &sql, &params).await?)?;
    }

    for insert in &changes.inserts {
        if insert.is_empty() {
            execute(client, &format!("INSERT INTO {name} DEFAULT VALUES"), &[]).await?;
            continue;
        }
        let mut params = Vec::new();
        let mut names = Vec::new();
        let mut values = Vec::new();
        for (column, value) in insert {
            let info = find_column(columns, column)?;
            params.push(value.clone());
            names.push(quote_ident(column));
            values.push(format!("${}::text::{}", params.len(), info.data_type));
        }
        let sql = format!("INSERT INTO {name} ({}) VALUES ({})", names.join(", "), values.join(", "));
        execute(client, &sql, &params).await?;
    }
    Ok(())
}

fn where_clause(filter: Option<&str>) -> String {
    match filter.map(str::trim) {
        Some(filter) if !filter.is_empty() => format!(" WHERE ({filter})"),
        _ => String::new(),
    }
}

// ── Commands ──────────────────────────────────────────────────────────────

/// Connects and disconnects, returning the server's version.
#[tauri::command]
pub async fn sql_test_connection(args: ConnectArgs) -> Result<String, String> {
    let (client, _) = open_client(&args).await?;
    let row = client
        .query_one("SHOW server_version", &[])
        .await
        .map_err(|e| describe_error(&e, None))?;
    Ok(row.get(0))
}

/// Opens a session and returns its id.
#[tauri::command]
pub async fn sql_connect(args: ConnectArgs, state: State<'_, SqlState>) -> Result<String, String> {
    let ((query, tls), (browse, _)) = try_join(open_client(&args), open_client(&args)).await?;
    let cancel = query.cancel_token();
    let id = uuid::Uuid::new_v4().to_string();
    let session = Session { query, browse, cancel, tls };
    state.sessions.lock().await.insert(id.clone(), Arc::new(session));
    Ok(id)
}

#[tauri::command]
pub async fn sql_disconnect(session_id: String, state: State<'_, SqlState>) -> Result<(), String> {
    state.sessions.lock().await.remove(&session_id);
    Ok(())
}

#[tauri::command]
pub fn sql_save_password(connection_id: String, password: String) -> Result<(), String> {
    keyring::Entry::new(KEYRING_SERVICE, &connection_id)
        .and_then(|entry| entry.set_password(&password))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn sql_forget_password(connection_id: String) -> Result<(), String> {
    let entry = keyring::Entry::new(KEYRING_SERVICE, &connection_id).map_err(|e| e.to_string())?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn sql_list_databases(session_id: String, state: State<'_, SqlState>) -> Result<Vec<String>, String> {
    let session = state.session(&session_id).await?;
    let rows = session
        .browse
        .query(
            "SELECT datname::text FROM pg_database WHERE NOT datistemplate AND datallowconn ORDER BY 1",
            &[],
        )
        .await
        .map_err(|e| describe_error(&e, None))?;
    Ok(rows.iter().map(|r| r.get(0)).collect())
}

#[tauri::command]
pub async fn sql_list_tables(session_id: String, state: State<'_, SqlState>) -> Result<Vec<TableEntry>, String> {
    let session = state.session(&session_id).await?;
    let rows = session
        .browse
        .query(
            "SELECT n.nspname::text, c.relname::text,
                    CASE c.relkind WHEN 'v' THEN 'view'
                                   WHEN 'm' THEN 'materialized view'
                                   WHEN 'f' THEN 'foreign table'
                                   ELSE 'table' END
             FROM pg_class c
             JOIN pg_namespace n ON n.oid = c.relnamespace
             WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f')
               AND NOT c.relispartition
               AND n.nspname <> 'information_schema'
               AND n.nspname NOT LIKE 'pg\\_%'
             ORDER BY 1, 2",
            &[],
        )
        .await
        .map_err(|e| describe_error(&e, None))?;
    Ok(rows
        .iter()
        .map(|r| TableEntry { schema: r.get(0), name: r.get(1), kind: r.get(2) })
        .collect())
}

#[tauri::command]
pub async fn sql_table_columns(
    session_id: String,
    schema: String,
    table: String,
    state: State<'_, SqlState>,
) -> Result<Vec<ColumnInfo>, String> {
    let session = state.session(&session_id).await?;
    read_columns(&session.browse, &schema, &table).await
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn sql_fetch_rows(
    session_id: String,
    schema: String,
    table: String,
    filter: Option<String>,
    order: Option<RowOrder>,
    limit: i64,
    offset: i64,
    state: State<'_, SqlState>,
) -> Result<Vec<Vec<Option<String>>>, String> {
    let session = state.session(&session_id).await?;
    let columns = read_columns(&session.browse, &schema, &table).await?;

    // Always end on the primary key, so that rows keep their place from page to page.
    let mut order_by = Vec::new();
    if let Some(order) = &order {
        find_column(&columns, &order.column)?;
        let direction = if order.descending { "DESC" } else { "ASC" };
        order_by.push(format!("{} {direction}", quote_ident(&order.column)));
    }
    for column in columns.iter().filter(|c| c.primary_key) {
        if order.as_ref().map(|o| o.column.as_str()) != Some(column.name.as_str()) {
            order_by.push(quote_ident(&column.name));
        }
    }
    let order_by = if order_by.is_empty() {
        String::new()
    } else {
        format!(" ORDER BY {}", order_by.join(", "))
    };

    let limit = limit.clamp(1, GRID_PAGE_LIMIT);
    let offset = offset.max(0);
    let sql = format!(
        "SELECT * FROM {}{}{order_by} LIMIT {limit} OFFSET {offset}",
        table_name(&schema, &table),
        where_clause(filter.as_deref()),
    );
    let mut results = run_statements(&session.browse, &sql, GRID_PAGE_LIMIT as usize).await?;
    Ok(results.pop().map(|r| r.rows).unwrap_or_default())
}

#[tauri::command]
pub async fn sql_count_rows(
    session_id: String,
    schema: String,
    table: String,
    filter: Option<String>,
    state: State<'_, SqlState>,
) -> Result<i64, String> {
    let session = state.session(&session_id).await?;
    let sql = format!(
        "SELECT count(*) FROM {}{}",
        table_name(&schema, &table),
        where_clause(filter.as_deref()),
    );
    let row = session.browse.query_one(&sql, &[]).await.map_err(|e| describe_error(&e, None))?;
    Ok(row.get(0))
}

/// Applies edits from the grid: all of them, or if any one fails, none of them.
#[tauri::command]
pub async fn sql_apply_changes(
    session_id: String,
    schema: String,
    table: String,
    changes: TableChanges,
    state: State<'_, SqlState>,
) -> Result<(), String> {
    let session = state.session(&session_id).await?;
    let client = &session.browse;
    // Read here rather than taken from the page: these end up in the SQL.
    let columns = read_columns(client, &schema, &table).await?;

    client.batch_execute("BEGIN").await.map_err(|e| describe_error(&e, None))?;
    match apply_in_transaction(client, &schema, &table, &columns, &changes).await {
        Ok(()) => client.batch_execute("COMMIT").await.map_err(|e| describe_error(&e, None)),
        Err(e) => {
            let _ = client.batch_execute("ROLLBACK").await;
            Err(e)
        }
    }
}

/// Runs whatever is in the editor. Several statements sent together succeed or fail
/// together, unless they manage their own transactions.
#[tauri::command]
pub async fn sql_run_query(session_id: String, sql: String, state: State<'_, SqlState>) -> Result<QueryOutcome, String> {
    let session = state.session(&session_id).await?;
    let started = Instant::now();
    let results = run_statements(&session.query, &sql, QUERY_ROW_LIMIT).await?;
    Ok(QueryOutcome { results, elapsed_ms: started.elapsed().as_millis() as u64 })
}

#[tauri::command]
pub async fn sql_cancel_query(session_id: String, state: State<'_, SqlState>) -> Result<(), String> {
    let session = state.session(&session_id).await?;
    session
        .cancel
        .cancel_query(session.tls.clone())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(name: &str, data_type: &str, primary_key: bool) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            data_type: data_type.into(),
            nullable: !primary_key,
            default_value: None,
            primary_key,
        }
    }

    #[test]
    fn quotes_identifiers() {
        assert_eq!(quote_ident("users"), "\"users\"");
        assert_eq!(quote_ident("we\"ird; DROP"), "\"we\"\"ird; DROP\"");
        assert_eq!(table_name("public", "Order"), "\"public\".\"Order\"");
    }

    #[test]
    fn finds_the_line_of_an_error() {
        let sql = "select 1;\nselect oops;\n";
        assert_eq!(line_of_position(sql, 1), 1);
        assert_eq!(line_of_position(sql, 11), 2);
    }

    #[test]
    fn key_needs_every_primary_key_column() {
        let columns = [column("a", "integer", true), column("b", "text", true), column("c", "text", false)];
        let mut params = vec![Some("first".to_string())];

        let full = HashMap::from([("a".to_string(), Some("1".to_string())), ("b".to_string(), Some("x".to_string()))]);
        let condition = key_condition(&full, &columns, &mut params).unwrap();
        assert_eq!(condition, "\"a\" = $2::text::integer AND \"b\" = $3::text::text");
        assert_eq!(params.len(), 3);

        let partial = HashMap::from([("a".to_string(), Some("1".to_string()))]);
        assert!(key_condition(&partial, &columns, &mut Vec::new()).is_err());
    }

    #[test]
    fn key_needs_a_primary_key() {
        let columns = [column("c", "text", false)];
        assert!(key_condition(&HashMap::new(), &columns, &mut Vec::new()).is_err());
    }

    #[test]
    fn empty_filters_add_nothing() {
        assert_eq!(where_clause(None), "");
        assert_eq!(where_clause(Some("  ")), "");
        assert_eq!(where_clause(Some("id > 3")), " WHERE (id > 3)");
    }
}
