use rusqlite::{Connection, ToSql};
use std::path::Path;

#[derive(Debug)]
pub enum DatabaseError {
    Sql(rusqlite::Error),
    InvalidParameter(String),
}

impl From<rusqlite::Error> for DatabaseError {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

pub struct Database {
    connection: Connection,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self, DatabaseError> {
        Ok(Self {
            connection: Connection::open(path)?,
        })
    }

    pub fn open_in_memory() -> Result<Self, DatabaseError> {
        Ok(Self {
            connection: Connection::open_in_memory()?,
        })
    }

    pub fn execute(&self, sql: &str, parameters: &[&dyn ToSql]) -> Result<usize, DatabaseError> {
        Ok(self.connection.execute(sql, parameters)?)
    }

    pub fn execute_batch(&self, sql: &str) -> Result<(), DatabaseError> {
        self.connection.execute_batch(sql)?;
        Ok(())
    }

    pub fn query_i64(&self, sql: &str) -> Result<Vec<i64>, DatabaseError> {
        let mut statement = self.connection.prepare(sql)?;
        let rows = statement.query_map([], |row| row.get::<_, i64>(0))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(DatabaseError::Sql)
    }

    pub fn query_text(&self, sql: &str) -> Result<Vec<String>, DatabaseError> {
        let mut statement = self.connection.prepare(sql)?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(DatabaseError::Sql)
    }

    pub fn transaction(&mut self) -> Result<DatabaseTransaction<'_>, DatabaseError> {
        let transaction = self.connection.transaction()?;
        Ok(DatabaseTransaction { transaction })
    }
}

pub struct DatabaseTransaction<'connection> {
    transaction: rusqlite::Transaction<'connection>,
}

impl DatabaseTransaction<'_> {
    pub fn execute(&self, sql: &str, parameters: &[&dyn ToSql]) -> Result<usize, DatabaseError> {
        Ok(self.transaction.execute(sql, parameters)?)
    }

    pub fn commit(self) -> Result<(), DatabaseError> {
        self.transaction.commit()?;
        Ok(())
    }

    pub fn rollback(self) -> Result<(), DatabaseError> {
        self.transaction.rollback()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executes_real_sqlite_queries() {
        let database = Database::open_in_memory().unwrap();
        database
            .execute_batch(
                "CREATE TABLE users(id INTEGER PRIMARY KEY, name TEXT NOT NULL); \
                 INSERT INTO users(name) VALUES ('Vykro');",
            )
            .unwrap();
        assert_eq!(database.query_i64("SELECT id FROM users").unwrap(), vec![1]);
        assert_eq!(
            database.query_text("SELECT name FROM users").unwrap(),
            vec!["Vykro"]
        );
    }

    #[test]
    fn supports_real_transactions() {
        let mut database = Database::open_in_memory().unwrap();
        database
            .execute_batch("CREATE TABLE items(value INTEGER NOT NULL);")
            .unwrap();
        {
            let transaction = database.transaction().unwrap();
            transaction
                .execute("INSERT INTO items(value) VALUES (?1)", &[&42])
                .unwrap();
            transaction.commit().unwrap();
        }
        assert_eq!(
            database.query_i64("SELECT value FROM items").unwrap(),
            vec![42]
        );
    }
}
