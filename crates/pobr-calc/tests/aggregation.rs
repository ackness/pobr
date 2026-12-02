#![allow(clippy::all)]

#[path = "support/tables.rs"]
mod support;

#[path = "aggregation/mod_db.rs"]
mod mod_db;
#[path = "aggregation/mod_db_traced.rs"]
mod mod_db_traced;
#[path = "aggregation/trace.rs"]
mod trace;
