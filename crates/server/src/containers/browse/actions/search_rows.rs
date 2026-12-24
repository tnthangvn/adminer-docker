use ig_core::{AppError, ErrorCode, RowPage, RowSearch};

use crate::containers::{
    browse::{limits::check_filters, row_routes::TableParams},
    connection::registry::Registry,
};

const MAX_ROWS: u32 = 1000;

pub async fn run(
    registry: &Registry,
    table: &TableParams,
    search: &RowSearch,
) -> Result<RowPage, AppError> {
    if !(1..=MAX_ROWS).contains(&search.limit) || search.text_limit == 0 {
        return Err(ErrorCode::RequestInvalid.into());
    }
    check_filters(&search.filters)?;
    let driver = registry.sql(&table.connection_id)?;
    driver.search_rows(table.path(), search).await
}
