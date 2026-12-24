use ig_core::{CellInput, ErrorCode, Filter, FilterOp, RowValues};

const MAX_REGEX_LENGTH: usize = 1000;
const MAX_EXPRESSION_LENGTH: usize = 10_000;

pub fn check_filters(filters: &[Filter]) -> Result<(), ErrorCode> {
    let is_too_long = |filter: &Filter| {
        matches!(filter.op, FilterOp::Matches | FilterOp::NotMatches)
            && filter
                .value
                .as_deref()
                .is_some_and(|regex| regex.chars().count() > MAX_REGEX_LENGTH)
    };
    if filters.iter().any(is_too_long) {
        return Err(ErrorCode::RequestInvalid);
    }
    Ok(())
}

pub fn check_values(values: &RowValues) -> Result<(), ErrorCode> {
    let is_too_long = |value: &CellInput| {
        matches!(value, CellInput::Expression { sql } if {
            sql.chars().count() > MAX_EXPRESSION_LENGTH
        })
    };
    if values.values().any(is_too_long) {
        return Err(ErrorCode::RequestInvalid);
    }
    Ok(())
}
