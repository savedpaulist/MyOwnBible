//! Minimal databases used by the registry and application tests.
use std::path::Path;
pub fn bible(dir: &Path, name: &str) -> sqlez::connection::Connection {
    let path = dir.join(format!("{name}.sqlite3"));
    let connection = sqlez::connection::Connection::open_file(path.to_str().unwrap());
    connection
        .exec("CREATE TABLE info(name TEXT, value TEXT)")
        .unwrap()()
    .unwrap();
    connection
        .exec(
            "CREATE TABLE verses(\
                   book_number INTEGER, chapter INTEGER, verse INTEGER, text TEXT)",
        )
        .unwrap()()
    .unwrap();
    connection
        .exec(
            "CREATE TABLE books(\
                   book_number INTEGER, short_name TEXT, long_name TEXT)",
        )
        .unwrap()()
    .unwrap();
    connection
}
pub fn dictionary(dir: &Path, name: &str, rich: bool) -> sqlez::connection::Connection {
    let path = dir.join(format!("{name}.dictionary.sqlite3"));
    let connection = sqlez::connection::Connection::open_file(path.to_str().unwrap());
    connection
        .exec("CREATE TABLE info(name TEXT, value TEXT)")
        .unwrap()()
    .unwrap();
    connection
        .exec("INSERT INTO info VALUES('is_strong', 'true')")
        .unwrap()()
    .unwrap();
    if rich {
        connection
            .exec(
                "CREATE TABLE dictionary(\
                       topic TEXT, definition TEXT, lexeme TEXT, \
                       transliteration TEXT, pronunciation TEXT, short_definition TEXT)",
            )
            .unwrap()()
        .unwrap();
    } else {
        connection
            .exec("CREATE TABLE dictionary(topic TEXT, definition TEXT)")
            .unwrap()()
        .unwrap();
    }
    connection
}
