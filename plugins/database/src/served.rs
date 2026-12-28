//! A database on a server, whichever kind that is.

use std::{path::Path, time::Duration};

use everytest_plugin_sdk::Result;
use everytest_service_sdk::Changes;
use serde_json::{Map, Value};

use crate::{
    Row, mysql,
    pool::{Hosts, Setup},
    postgres,
};

#[derive(Default)]
pub struct Servers {
    postgres: Hosts<postgres::Postgres>,
    mysql: Hosts<mysql::Mysql>,
}

pub enum Database {
    Postgres(postgres::Database),
    Mysql(mysql::Database),
}

/// Whether an address, an image or the name of a program is about MySQL or one of its kind.
fn is_mysql(wanted: &str) -> bool {
    let kind = wanted.split_once("://").map_or(wanted, |(scheme, _)| scheme);
    ["mysql", "mariadb", "percona"].iter().any(|name| kind.contains(name))
}

impl Servers {
    pub async fn prepare(&self, sessions: usize, at_once: usize) {
        tokio::join!(self.postgres.prepare(sessions, at_once), self.mysql.prepare(sessions, at_once));
    }

    /// Opens a new database on `server`, with what the files of `setup` put there.
    pub async fn make(&self, server: &str, setup: &Setup) -> Result<Database> {
        Ok(if is_mysql(server) {
            Database::Mysql(mysql::Database::make(&self.mysql, server, setup).await?)
        } else {
            Database::Postgres(postgres::Database::make(&self.postgres, server, setup).await?)
        })
    }

    pub async fn shutdown(&self) {
        tokio::join!(self.postgres.shutdown(), self.mysql.shutdown());
    }
}

macro_rules! ask {
    ($of:expr, $database:ident => $answer:expr) => {
        match $of {
            Database::Postgres($database) => $answer,
            Database::Mysql($database) => $answer,
        }
    };
}

impl Database {
    /// Opens the database that the test named.
    pub async fn open(address: &str) -> Result<Self> {
        Ok(if is_mysql(address) {
            Self::Mysql(mysql::Database::open(address).await?)
        } else {
            Self::Postgres(postgres::Database::open(address).await?)
        })
    }

    pub fn close(&self) {
        ask!(self, database => database.close());
    }

    pub fn address(&self) -> &str {
        ask!(self, database => database.address())
    }

    pub fn changes(&self) -> Changes {
        ask!(self, database => database.changes())
    }

    pub async fn clear(&self) -> Result<()> {
        ask!(self, database => database.clear().await)
    }

    pub async fn run_file(&self, file: &Path, statements: &str) -> Result<()> {
        ask!(self, database => database.run_file(file, statements).await)
    }

    pub async fn run(&self, sql: &str, values: &[Value], limit: Duration) -> Result<u64> {
        ask!(self, database => database.run(sql, values, limit).await)
    }

    pub async fn insert(&self, table: &str, rows: &[&Value], limit: Duration) -> Result<()> {
        ask!(self, database => database.insert(table, rows, limit).await)
    }

    pub async fn query(&self, sql: &str, values: &[Value], limit: Duration) -> Result<Vec<Row>> {
        ask!(self, database => database.query(sql, values, limit).await)
    }

    pub async fn table(&self, name: &str, columns: Option<&Map<String, Value>>, limit: Duration) -> Result<Vec<Row>> {
        ask!(self, database => database.table(name, columns, limit).await)
    }

    pub async fn summary(&self) -> Result<Vec<String>> {
        ask!(self, database => database.summary().await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kind_of_a_server_is_in_what_it_is_called() {
        for wanted in ["mysql", "mysql:9", "mariadb:11", "percona/percona-server:8.4", "mariadb://ada@db/shop"] {
            assert!(is_mysql(wanted), "{wanted}");
        }
        for wanted in ["postgres", "pgvector/pgvector:pg17", "postgres://mysql@db/mysql"] {
            assert!(!is_mysql(wanted), "{wanted}");
        }
    }
}
