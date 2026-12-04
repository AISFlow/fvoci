//! One statement that writes, on the database of a server of the real-server browser
//! tests, past the wall between organizations: for what a test sets up that no request
//! can (`apps/web/e2e-live/support.ts`).
//!
//! ```text
//! live_sql <data folder> <statement>
//! ```
//!
//! The database is the one `live_database` wrote into `database.json` of the server's
//! data folder. It prints how many rows the statement changed.

use std::io::Write as _;
use std::path::PathBuf;

use anyhow::Context as _;
use fvoci_store::Store;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let data = PathBuf::from(arguments.next().context("missing data folder")?);
    let statement = arguments.next().context("missing statement")?;
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(data.join("database.json"))?)?;
    let connection = written["database_connection"]
        .as_str()
        .context("database.json names no database_connection")?;
    let store = Store::open(connection).await?;
    #[expect(
        clippy::disallowed_methods,
        reason = "a browser test sets up rows of an organization no request can"
    )]
    let changed = store.system().execute_unchecked(&statement).await;
    store.close().await;
    writeln!(std::io::stdout().lock(), "{}", changed?)?;
    Ok(())
}
