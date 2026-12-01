use crate::aggregate;
use crate::error::{Error, Result};
use crate::parser::{parse, BinOp, Expr, Projection, Statement};
use crate::table::{Column, Database, Schema};
use crate::value::Value;
fn join_key(value: &Value) -> String {
    match value {
        Value::Int(n) => format!("number:{}", (*n as f64).to_bits()),
        Value::Real(n) => format!("number:{}", (*n + 0.0).to_bits()),
        _ => format!("{:?}", value),
    }
}

#[derive(Debug, PartialEq)]
pub struct QueryResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Value>>,
    pub affected: usize,
    pub truncated: bool,
}

impl QueryResult {
    fn affected(count: usize) -> QueryResult {
        QueryResult {
            columns: Vec::new(),
            rows: Vec::new(),
            affected: count,
            truncated: false,
        }
    }
}

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(Error::InvalidInput(message.into()))
}

pub fn execute(db: &Database, sql: &str) -> Result<QueryResult> {
    run(db, parse(sql)?)
}

pub fn run(db: &Database, statement: Statement) -> Result<QueryResult> {
    match statement {
        Statement::CreateTable { name, columns } => {
            let primary_key = columns.iter().position(|c| c.primary_key).unwrap_or(0);
            let columns = columns
                .into_iter()
                .map(|c| Column {
                    name: c.name,
                    ty: c.ty,
                })
                .collect();
            db.create_table(Schema {
                name,
                columns,
                primary_key,
            })?;
            Ok(QueryResult::affected(0))
        }
        Statement::DropTable { name } => {
            db.drop_table(&name)?;
            Ok(QueryResult::affected(0))
        }
        Statement::Insert {
            table,
            columns,
            rows,
        } => insert(db, &table, columns, rows),
        Statement::Select {
            table,
            projection,
            filter,
            group_by,
            having,
            order_by,
            limit,
            offset,
        } => select(
            db,
            &table,
            projection,
            filter,
            group_by,
            having,
            order_by,
            limit,
            offset,
            (MAX_MATERIALIZED_ROWS, MAX_MATERIALIZED_BYTES),
        ),
        Statement::Update {
            table,
            sets,
            filter,
        } => update(db, &table, sets, filter),
        Statement::Delete { table, filter } => delete(db, &table, filter),
        Statement::Join {
            left,
            right,
            left_col,
            right_col,
            projection,
            filter,
            order_by,
            limit,
            offset,
        } => join(
            db, &left, &right, &left_col, &right_col, projection, order_by, filter, limit, offset,
        ),
    }
}
fn join_column(
    name: &str,
    left: &str,
    right: &str,
    ls: &Schema,
    rs: &Schema,
) -> Result<(bool, usize)> {
    if let Some((table, column)) = name.split_once('.') {
        if table == left {
            return column_position(ls, column).map(|i| (false, i));
        }
        if table == right {
            return column_position(rs, column).map(|i| (true, i));
        }
        return fail(format!("unknown table in {name}"));
    }
    match (ls.column_index(name), rs.column_index(name)) {
        (Some(i), None) => Ok((false, i)),
        (None, Some(i)) => Ok((true, i)),
        (Some(_), Some(_)) => fail(format!("ambiguous column: {name}")),
        (None, None) => fail(format!("no such column: {name}")),
    }
}
fn join(
    db: &Database,
    left: &str,
    right: &str,
    left_col: &str,
    right_col: &str,
    projection: Projection,
    order_by: Vec<(String, bool)>,
    filter: Option<Expr>,
    limit: Option<usize>,
    offset: usize,
) -> Result<QueryResult> {
    let ls = db.schema(left)?;
    let rs = db.schema(right)?;
    let a = join_column(left_col, left, right, &ls, &rs)?;
    let b = join_column(right_col, left, right, &ls, &rs)?;
    if a.0 == b.0 {
        return fail("JOIN condition must compare one column from each table");
    }
    let (li, ri) = if a.0 { (b.1, a.1) } else { (a.1, b.1) };
    let mut picks: Vec<(bool, usize)> = Vec::new();
    let mut columns: Vec<String> = Vec::new();
    match projection {
        Projection::All => {
            for (i, c) in ls.columns.iter().enumerate() {
                picks.push((false, i));
                columns.push(c.name.clone());
            }
            for (i, c) in rs.columns.iter().enumerate() {
                picks.push((true, i));
                columns.push(c.name.clone());
            }
        }
        Projection::Columns(names) => {
            for name in names {
                picks.push(join_column(&name, left, right, &ls, &rs)?);
                columns.push(
                    name.split_once('.')
                        .map(|(_, c)| c.to_string())
                        .unwrap_or(name.clone()),
                );
            }
        }
        _ => return fail("JOIN supports only * or a column list"),
    }
    let combined = Schema {
        name: String::new(),
        primary_key: 0,
        columns: ls
            .columns
            .iter()
            .map(|c| Column {
                name: format!("{}.{}", left, c.name),
                ty: c.ty.clone(),
            })
            .chain(rs.columns.iter().map(|c| Column {
                name: format!("{}.{}", right, c.name),
                ty: c.ty.clone(),
            }))
            .collect(),
    };
    if let Some(f) = &filter {
        check_columns(f, &combined)?;
    }
    let left_rows = bounded_rows(db, left, MAX_MATERIALIZED_ROWS, MAX_MATERIALIZED_BYTES)?;
    let right_rows = bounded_rows(db, right, MAX_MATERIALIZED_ROWS, MAX_MATERIALIZED_BYTES)?;
    let mut index: std::collections::HashMap<String, Vec<usize>> = std::collections::HashMap::new();
    for (n, row) in right_rows.iter().enumerate() {
        if row[ri] != Value::Null {
            index.entry(join_key(&row[ri])).or_default().push(n);
        }
    }
    let mut rows: Vec<Vec<Value>> = Vec::new();
    let mut truncated = false;
    for lrow in &left_rows {
        if lrow[li] == Value::Null {
            continue;
        }
        let Some(hits) = index.get(&join_key(&lrow[li])) else {
            continue;
        };
        for &n in hits {
            if lrow[li].compare(&right_rows[n][ri]) != std::cmp::Ordering::Equal {
                continue;
            }
            if rows.len() >= MAX_MATERIALIZED_ROWS {
                truncated = true;
                break;
            }
            let rrow = &right_rows[n];
            if let Some(f) = &filter {
                let mut full = lrow.clone();
                full.extend(rrow.iter().cloned());
                if !passes(f, &combined, &full)? {
                    continue;
                }
            }
            rows.push(
                picks
                    .iter()
                    .map(|&(r, i)| if r { rrow[i].clone() } else { lrow[i].clone() })
                    .collect(),
            );
        }
    }
    let mut order_keys: Vec<(usize, bool)> = Vec::new();
    for (name, desc) in &order_by {
        let bare = name
            .split_once('.')
            .map(|(_, c)| c)
            .unwrap_or(name.as_str());
        match columns.iter().position(|c| c == bare) {
            Some(i) => order_keys.push((i, *desc)),
            None => {
                return fail(format!(
                    "ORDER BY column must be in the select list: {name}"
                ))
            }
        }
    }
    if !order_keys.is_empty() {
        rows.sort_by(|a, b| {
            for (i, desc) in &order_keys {
                let o = a[*i].compare(&b[*i]);
                if o != std::cmp::Ordering::Equal {
                    return if *desc { o.reverse() } else { o };
                }
            }
            std::cmp::Ordering::Equal
        });
    }
    rows.drain(..offset.min(rows.len()));
    let rows: Vec<_> = match limit {
        Some(n) => rows.into_iter().take(n).collect(),
        None => rows,
    };
    Ok(QueryResult {
        columns,
        rows,
        affected: 0,
        truncated,
    })
}

fn column_position(schema: &Schema, name: &str) -> Result<usize> {
    match schema.column_index(name) {
        Some(i) => Ok(i),
        None => fail(format!("no such column: {name}")),
    }
}

fn insert(
    db: &Database,
    table: &str,
    columns: Option<Vec<String>>,
    rows: Vec<Vec<Expr>>,
) -> Result<QueryResult> {
    let schema = db.schema(table)?;
    let targets: Vec<usize> = match columns {
        None => (0..schema.columns.len()).collect(),
        Some(names) => {
            let mut targets = Vec::new();
            for name in &names {
                let index = column_position(&schema, name)?;
                if targets.contains(&index) {
                    return fail(format!("column listed twice: {name}"));
                }
                targets.push(index);
            }
            targets
        }
    };
    let mut full_rows = Vec::new();
    for exprs in &rows {
        if exprs.len() != targets.len() {
            return fail("wrong number of values");
        }
        let mut row = vec![Value::Null; schema.columns.len()];
        for (expr, index) in exprs.iter().zip(&targets) {
            row[*index] = eval(expr, None)?;
        }
        full_rows.push(row);
    }
    db.insert_many(table, &full_rows)?;
    Ok(QueryResult::affected(full_rows.len()))
}

pub const MAX_MATERIALIZED_ROWS: usize = 1_000_000;

pub const MAX_MATERIALIZED_BYTES: usize = 128 * 1024 * 1024;

pub fn bounded_rows(
    db: &Database,
    table: &str,
    max_rows: usize,
    max_bytes: usize,
) -> Result<Vec<Vec<Value>>> {
    let schema = db.schema(table)?;
    matching_rows_limited(db, &schema, &None, Some((max_rows, max_bytes)))
}
pub fn matching_rows_limited(
    db: &Database,
    schema: &Schema,
    filter: &Option<Expr>,
    limit: Option<(usize, usize)>,
) -> Result<Vec<Vec<Value>>> {
    if let Some(expr) = filter {
        check_columns(expr, schema)?;
    }
    let mut matched = Vec::new();
    let mut bytes = 0usize;
    db.scan_each(&schema.name, 64, |row, size| {
let keep = match filter {
Some(expr) => passes(expr, schema, &row)?,
None => true,
};
if keep {
bytes += size;
matched.push(row);
if let Some((max_rows, max_bytes)) = limit {
if matched.len() > max_rows || bytes > max_bytes { return Err(crate::error::Error::InvalidInput(format!("query matches more than {} rows or {} bytes, add a WHERE clause to narrow it", max_rows, max_bytes))); }
}
}
Ok(true)
})?;
    Ok(matched)
}

pub fn select(
    db: &Database,
    table: &str,
    projection: Projection,
    filter: Option<Expr>,
    group_by: Vec<String>,
    having: Option<Vec<Vec<(crate::aggregate::Aggregate, BinOp, Value)>>>,
    order_by: Vec<(String, bool)>,
    limit: Option<usize>,
    offset: usize,
    materialize: (usize, usize),
) -> Result<QueryResult> {
    let schema = db.schema(table)?;
    if let Projection::Distinct(names) = &projection {
        if !group_by.is_empty() {
            return fail("SELECT DISTINCT is not supported with GROUP BY");
        }
        return distinct_select(
            db,
            &schema,
            names,
            &filter,
            &order_by,
            limit,
            offset,
            (materialize.0, materialize.1 / (names.len() + 1)),
        );
    }
    if !group_by.is_empty() || matches!(projection, Projection::Items(_)) {
        return grouped_select(
            db,
            &schema,
            &projection,
            filter,
            &group_by,
            having,
            order_by,
            limit,
            offset,
            materialize,
        );
    }
    if let Projection::Aggregates(items) = &projection {
        if !order_by.is_empty() {
            return fail("ORDER BY is not supported with aggregates");
        }
        let rows = matching_rows_limited(db, &schema, &filter, Some(materialize))?;
        let mut columns = Vec::new();
        let mut values = Vec::new();
        for item in items {
            let index = match &item.column {
                Some(name) => Some(column_position(&schema, name)?),
                None => None,
            };
            columns.push(item.label());
            match aggregate::evaluate(item.func, index, &rows) {
                Ok(value) => values.push(value),
                Err(message) => return fail(message),
            }
        }
        let rows = if limit == Some(0) || offset > 0 {
            Vec::new()
        } else {
            vec![values]
        };
        return Ok(QueryResult {
            columns,
            rows,
            affected: 0,
            truncated: false,
        });
    }
    let names: Vec<String> = match projection {
        Projection::All => schema.columns.iter().map(|c| c.name.clone()).collect(),
        Projection::Columns(names) => names,
        Projection::Aggregates(_) => Vec::new(),
        Projection::Items(_) => Vec::new(),
        Projection::Distinct(_) => Vec::new(),
    };
    let mut indexes = Vec::new();
    for name in &names {
        indexes.push(column_position(&schema, name)?);
    }
    let mut order = Vec::new();
    for (name, descending) in &order_by {
        order.push((column_position(&schema, name)?, *descending));
    }
    let top_keep = limit
        .or(Some(MAX_RESULT_ROWS))
        .map(|l| {
            offset
                .saturating_add(l.min(MAX_RESULT_ROWS))
                .saturating_add(1)
        })
        .filter(|k| *k <= 2 * MAX_RESULT_ROWS + 1);
    let mut rows = match (order.len(), top_keep) {
        (0, _) => matching_rows_window(db, &schema, &filter, offset, limit)?,
        (1, Some(keep)) => matching_rows_top(db, &schema, &filter, order[0].0, order[0].1, keep)?,
        _ => matching_rows_limited(db, &schema, &filter, Some(materialize))?,
    };
    if !order.is_empty() {
        rows.sort_by(|a, b| {
            for (index, descending) in &order {
                let ordering = a[*index].compare(&b[*index]);
                let ordering = if *descending {
                    ordering.reverse()
                } else {
                    ordering
                };
                if ordering != std::cmp::Ordering::Equal {
                    return ordering;
                }
            }
            std::cmp::Ordering::Equal
        });
    }
    if !order.is_empty() {
        rows.drain(..offset.min(rows.len()));
    }
    let truncated = cap_rows(&mut rows, limit);
    let rows = rows
        .into_iter()
        .map(|row| indexes.iter().map(|i| row[*i].clone()).collect())
        .collect();
    Ok(QueryResult {
        columns: names,
        rows,
        affected: 0,
        truncated,
    })
}

fn compare_keys(
    keys: &[usize],
    a: &[crate::value::Value],
    b: &[crate::value::Value],
) -> std::cmp::Ordering {
    for &key in keys {
        let ordering = a[key].compare(&b[key]);
        if ordering != std::cmp::Ordering::Equal {
            return ordering;
        }
    }
    std::cmp::Ordering::Equal
}

fn grouped_select(
    db: &Database,
    schema: &Schema,
    projection: &Projection,
    filter: Option<Expr>,
    group_by: &[String],
    having: Option<Vec<Vec<(crate::aggregate::Aggregate, BinOp, Value)>>>,
    order_by: Vec<(String, bool)>,
    limit: Option<usize>,
    offset: usize,
    materialize: (usize, usize),
) -> Result<QueryResult> {
    let items: Vec<crate::aggregate::SelectItem> = match projection {
        Projection::All => return fail("SELECT * is not supported with GROUP BY"),
        Projection::Distinct(_) => return fail("SELECT DISTINCT is not supported with GROUP BY"),
        Projection::Columns(names) => names
            .iter()
            .cloned()
            .map(crate::aggregate::SelectItem::Column)
            .collect(),
        Projection::Aggregates(list) => list
            .iter()
            .cloned()
            .map(crate::aggregate::SelectItem::Agg)
            .collect(),
        Projection::Items(items) => items.clone(),
    };
    if group_by.is_empty() {
        return fail("columns can only be selected next to aggregates when GROUP BY names them");
    }
    let mut keys = Vec::new();
    for name in group_by {
        let position = column_position(schema, name)?;
        if !keys.contains(&position) {
            keys.push(position);
        }
    }
    let mut columns = Vec::new();
    let mut plan = Vec::new();
    for item in &items {
        match item {
            crate::aggregate::SelectItem::Column(name) => {
                let position = column_position(schema, name)?;
                if !keys.contains(&position) {
                    return fail(format!("column {name} must appear in GROUP BY"));
                }
                columns.push(name.clone());
                plan.push((None, Some(position)));
            }
            crate::aggregate::SelectItem::Agg(aggregate) => {
                let index = match &aggregate.column {
                    Some(name) => Some(column_position(schema, name)?),
                    None => None,
                };
                columns.push(aggregate.label());
                plan.push((Some(aggregate.func), index));
            }
        }
    }
    let aggregate_order = |name| {
        columns
            .iter()
            .zip(plan.iter())
            .position(|(label, (func, _))| func.is_some() && label == name)
    };
    if order_by.len() > 1 {
        return fail("ORDER BY with GROUP BY takes one column");
    }
    let order = match order_by.first() {
        Some((name, descending)) if aggregate_order(name).is_some() => {
            aggregate_order(name).map(|output| (output, *descending))
        }
        Some((name, descending)) => {
            let position = column_position(schema, name)?;
            if !keys.contains(&position) {
                return fail("ORDER BY with GROUP BY must name a grouping column");
            }
            match plan
                .iter()
                .position(|(func, index)| func.is_none() && *index == Some(position))
            {
                Some(output) => Some((output, *descending)),
                None => return fail("ORDER BY column must be in the select list"),
            }
        }
        None => None,
    };
    let visible = columns.len();
    let mut checks = Vec::new();
    for (gi, group) in having.iter().flatten().enumerate() {
        for (aggregate, op, value) in group {
            let label = aggregate.label();
            let found = columns
                .iter()
                .zip(plan.iter())
                .position(|(name, (func, _))| func.is_some() && *name == label);
            let index = match found {
                Some(index) => index,
                None => {
                    let column = match &aggregate.column {
                        Some(name) => {
                            let at = column_position(schema, name)?;
                            if matches!(
                                aggregate.func,
                                crate::aggregate::AggFunc::Sum | crate::aggregate::AggFunc::Avg
                            ) && matches!(
                                schema.columns[at].ty,
                                crate::table::ColumnType::Text | crate::table::ColumnType::Bool
                            ) {
                                return fail(format!(
                                    "{} needs a numeric column",
                                    aggregate.func.name()
                                ));
                            }
                            Some(at)
                        }
                        None => None,
                    };
                    plan.push((Some(aggregate.func), column));
                    plan.len() - 1
                }
            };
            if checks.len() <= gi {
                checks.push(Vec::new());
            }
            checks[gi].push((index, op, value));
        }
    }
    let mut rows = matching_rows_limited(db, schema, &filter, Some(materialize))?;
    rows.sort_by(|a, b| compare_keys(&keys, a, b));
    let mut output: Vec<Vec<crate::value::Value>> = Vec::new();
    let mut start = 0;
    while start < rows.len() {
        let mut end = start + 1;
        while end < rows.len()
            && compare_keys(&keys, &rows[start], &rows[end]) == std::cmp::Ordering::Equal
        {
            end += 1;
        }
        let group = &rows[start..end];
        let mut line = Vec::new();
        for (func, index) in &plan {
            match func {
                Some(func) => match aggregate::evaluate(*func, *index, group) {
                    Ok(value) => line.push(value),
                    Err(message) => return fail(message),
                },
                None => line.push(
                    index
                        .map(|i| group[0][i].clone())
                        .unwrap_or(crate::value::Value::Null),
                ),
            }
        }
        output.push(line);
        start = end;
    }
    if !checks.is_empty() {
        let mut kept = Vec::new();
        for line in output {
            let mut any = false;
            for group in &checks {
                let mut all = true;
                for &(index, op, value) in group {
                    if binary(op.clone(), line[index].clone(), value.clone())? != Value::Bool(true)
                    {
                        all = false;
                        break;
                    }
                }
                if all {
                    any = true;
                    break;
                }
            }
            if any {
                kept.push(line);
            }
        }
        output = kept;
    }
    for line in output.iter_mut() {
        line.truncate(visible);
    }
    if let Some((position, descending)) = order {
        output.sort_by(|a, b| {
            let ordering = a[position].compare(&b[position]);
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        });
    }
    output.drain(..offset.min(output.len()));
    let truncated = cap_rows(&mut output, limit);
    Ok(QueryResult {
        columns,
        rows: output,
        affected: 0,
        truncated,
    })
}

fn update(
    db: &Database,
    table: &str,
    sets: Vec<(String, Expr)>,
    filter: Option<Expr>,
) -> Result<QueryResult> {
    update_limited(
        db,
        table,
        sets,
        filter,
        (MAX_MATERIALIZED_ROWS, MAX_MATERIALIZED_BYTES),
    )
}
pub fn update_limited(
    db: &Database,
    table: &str,
    sets: Vec<(String, Expr)>,
    filter: Option<Expr>,
    limit: (usize, usize),
) -> Result<QueryResult> {
    let schema = db.schema(table)?;
    let mut assignments = Vec::new();
    for (name, expr) in &sets {
        check_columns(expr, &schema)?;
        let index = column_position(&schema, name)?;
        if assignments
            .iter()
            .any(|(i, _): &(usize, &Expr)| *i == index)
        {
            return fail(format!("column assigned twice: {name}"));
        }
        assignments.push((index, expr));
    }
    let mut changes = Vec::new();
    for row in matching_rows_limited(db, &schema, &filter, Some(limit))? {
        let mut new_row = row.clone();
        for (index, expr) in &assignments {
            new_row[*index] = eval(expr, Some((&schema, &row)))?;
        }
        changes.push((row[schema.primary_key].clone(), new_row));
    }
    db.update_many(table, &changes)?;
    Ok(QueryResult::affected(changes.len()))
}

fn delete(db: &Database, table: &str, filter: Option<Expr>) -> Result<QueryResult> {
    delete_limited(
        db,
        table,
        filter,
        (MAX_MATERIALIZED_ROWS, MAX_MATERIALIZED_BYTES),
    )
}
pub fn delete_limited(
    db: &Database,
    table: &str,
    filter: Option<Expr>,
    limit: (usize, usize),
) -> Result<QueryResult> {
    let schema = db.schema(table)?;
    let keys: Vec<Value> = matching_rows_limited(db, &schema, &filter, Some(limit))?
        .into_iter()
        .map(|row| row[schema.primary_key].clone())
        .collect();
    db.delete_many(table, &keys)?;
    Ok(QueryResult::affected(keys.len()))
}

fn check_columns(expr: &Expr, schema: &Schema) -> Result<()> {
    match expr {
        Expr::Literal(_) => Ok(()),
        Expr::Column(name) => column_position(schema, name).map(|_| ()),
        Expr::Not(inner) | Expr::Neg(inner) | Expr::IsNull(inner, _) => {
            check_columns(inner, schema)
        }
        Expr::Binary(_, left, right) => {
            check_columns(left, schema)?;
            check_columns(right, schema)
        }
    }
}

fn passes(expr: &Expr, schema: &Schema, row: &[Value]) -> Result<bool> {
    match eval(expr, Some((schema, row)))? {
        Value::Bool(b) => Ok(b),
        Value::Null => Ok(false),
        _ => fail("WHERE must be a boolean expression"),
    }
}

fn truth(value: Value) -> Result<Option<bool>> {
    match value {
        Value::Bool(b) => Ok(Some(b)),
        Value::Null => Ok(None),
        _ => fail("expected a boolean"),
    }
}

pub fn eval(expr: &Expr, context: Option<(&Schema, &[Value])>) -> Result<Value> {
    match expr {
        Expr::Literal(v) => Ok(v.clone()),
        Expr::Column(name) => match context {
            Some((schema, row)) => Ok(row[column_position(schema, name)?].clone()),
            None => fail(format!("column not allowed here: {name}")),
        },
        Expr::IsNull(inner, negated) => {
            let is_null = eval(inner, context)? == Value::Null;
            Ok(Value::Bool(is_null != *negated))
        }
        Expr::Not(inner) => match truth(eval(inner, context)?)? {
            Some(b) => Ok(Value::Bool(!b)),
            None => Ok(Value::Null),
        },
        Expr::Neg(inner) => match eval(inner, context)? {
            Value::Null => Ok(Value::Null),
            Value::Int(n) => match n.checked_neg() {
                Some(v) => Ok(Value::Int(v)),
                None => fail("integer overflow"),
            },
            Value::Real(r) => Ok(Value::Real(-r)),
            _ => fail("cannot negate this value"),
        },
        Expr::Binary(op, left, right) => {
            let l = eval(left, context)?;
            let r = eval(right, context)?;
            binary(*op, l, r)
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum PatternItem {
    Any,
    One,
    Literal(char),
}

fn pattern_items(pattern: &[char], escape: Option<char>) -> Result<Vec<PatternItem>> {
    let mut items = Vec::new();
    let mut i = 0;
    while i < pattern.len() {
        let c = pattern[i];
        if Some(c) == escape {
            if i + 1 >= pattern.len() {
                return fail("LIKE pattern ends with the ESCAPE character");
            }
            items.push(PatternItem::Literal(pattern[i + 1]));
            i += 2;
            continue;
        }
        items.push(match c {
            '%' => PatternItem::Any,
            '_' => PatternItem::One,
            other => PatternItem::Literal(other),
        });
        i += 1;
    }
    Ok(items)
}

fn like_match(text: &[char], pattern: &[PatternItem]) -> bool {
    let mut t = 0;
    let mut p = 0;
    let mut star: Option<usize> = None;
    let mut mark = 0;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == PatternItem::Any {
            star = Some(p);
            mark = t;
            p += 1;
        } else if p < pattern.len()
            && (pattern[p] == PatternItem::One || pattern[p] == PatternItem::Literal(text[t]))
        {
            p += 1;
            t += 1;
        } else if let Some(s) = star {
            p = s + 1;
            mark += 1;
            t = mark;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == PatternItem::Any {
        p += 1;
    }
    p == pattern.len()
}
fn binary(op: BinOp, l: Value, r: Value) -> Result<Value> {
    match op {
        BinOp::And => {
            let (a, b) = (truth(l)?, truth(r)?);
            Ok(match (a, b) {
                (Some(false), _) | (_, Some(false)) => Value::Bool(false),
                (Some(true), Some(true)) => Value::Bool(true),
                _ => Value::Null,
            })
        }
        BinOp::Or => {
            let (a, b) = (truth(l)?, truth(r)?);
            Ok(match (a, b) {
                (Some(true), _) | (_, Some(true)) => Value::Bool(true),
                (Some(false), Some(false)) => Value::Bool(false),
                _ => Value::Null,
            })
        }
        BinOp::Like | BinOp::LikeEscape(_) => match (&l, &r) {
            (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
            (Value::Text(text), Value::Text(pattern)) => {
                let text: Vec<char> = text.chars().collect();
                let pattern: Vec<char> = pattern.chars().collect();
                let items = pattern_items(
                    &pattern,
                    if let BinOp::LikeEscape(c) = op {
                        Some(c)
                    } else {
                        None
                    },
                )?;
                Ok(Value::Bool(like_match(&text, &items)))
            }
            _ => fail("LIKE needs text on both sides"),
        },
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if l == Value::Null || r == Value::Null {
                return Ok(Value::Null);
            }
            let comparable = matches!(
                (&l, &r),
                (
                    Value::Int(_) | Value::Real(_),
                    Value::Int(_) | Value::Real(_)
                ) | (Value::Text(_), Value::Text(_))
                    | (Value::Bool(_), Value::Bool(_))
            );
            if !comparable {
                return fail("cannot compare values of different types");
            }
            let ordering = l.compare(&r);
            Ok(Value::Bool(match op {
                BinOp::Eq => ordering.is_eq(),
                BinOp::Ne => ordering.is_ne(),
                BinOp::Lt => ordering.is_lt(),
                BinOp::Le => ordering.is_le(),
                BinOp::Gt => ordering.is_gt(),
                _ => ordering.is_ge(),
            }))
        }
        _ => arithmetic(op, l, r),
    }
}

fn arithmetic(op: BinOp, l: Value, r: Value) -> Result<Value> {
    match (l, r) {
        (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
        (Value::Int(a), Value::Int(b)) => {
            let result = match op {
                BinOp::Add => a.checked_add(b),
                BinOp::Sub => a.checked_sub(b),
                BinOp::Mul => a.checked_mul(b),
                _ => {
                    if b == 0 {
                        return fail("division by zero");
                    }
                    a.checked_div(b)
                }
            };
            match result {
                Some(v) => Ok(Value::Int(v)),
                None => fail("integer overflow"),
            }
        }
        (a @ (Value::Int(_) | Value::Real(_)), b @ (Value::Int(_) | Value::Real(_))) => {
            let (a, b) = (as_real(&a), as_real(&b));
            if op == BinOp::Div && b == 0.0 {
                return fail("division by zero");
            }
            let result = match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Mul => a * b,
                _ => a / b,
            };
            if result.is_finite() {
                Ok(Value::Real(result))
            } else {
                fail("numeric overflow")
            }
        }
        _ => fail("arithmetic needs numbers"),
    }
}

fn as_real(value: &Value) -> f64 {
    match value {
        Value::Int(n) => *n as f64,
        Value::Real(r) => *r,
        _ => 0.0,
    }
}
use crate::parser::{parse_script, ScriptItem};

pub enum Outcome {
    Single(QueryResult),
    Transaction {
        committed: bool,
        results: Vec<QueryResult>,
    },
}

pub fn execute_script(db: &Database, sql: &str) -> Result<Outcome> {
    let mut items = parse_script(sql)?;
    if items.is_empty() {
        return fail("empty statement");
    }
    if !matches!(items[0], ScriptItem::Begin) {
        if items.len() > 1 {
            return fail("multiple statements require BEGIN and COMMIT");
        }
        return match items.remove(0) {
            ScriptItem::Statement(statement) => run(db, statement).map(Outcome::Single),
            _ => fail("COMMIT and ROLLBACK need BEGIN first"),
        };
    }
    let committed = match items.pop() {
        Some(ScriptItem::Commit) => true,
        Some(ScriptItem::Rollback) => false,
        _ => return fail("transaction must end with COMMIT or ROLLBACK"),
    };
    items.remove(0);
    let mut statements = Vec::new();
    for item in items {
        match item {
            ScriptItem::Statement(statement) => statements.push(statement),
            _ => return fail("nested or misplaced transaction control is not supported"),
        }
    }
    let results = db.transaction(committed, |view| {
        statements
            .into_iter()
            .map(|s| run(view, s))
            .collect::<Result<Vec<_>>>()
    })?;
    Ok(Outcome::Transaction { committed, results })
}

pub const MAX_RESULT_ROWS: usize = 10000;

fn cap_rows<T>(rows: &mut Vec<T>, limit: Option<usize>) -> bool {
    let wanted = limit.unwrap_or(usize::MAX);
    let truncated = rows.len() > MAX_RESULT_ROWS && wanted > MAX_RESULT_ROWS;
    rows.truncate(wanted.min(MAX_RESULT_ROWS));
    truncated
}

fn matching_rows_window(
    db: &Database,
    schema: &Schema,
    filter: &Option<Expr>,
    offset: usize,
    limit: Option<usize>,
) -> Result<Vec<Vec<Value>>> {
    if let Some(expr) = filter {
        check_columns(expr, schema)?;
    }
    let keep = limit
        .unwrap_or(usize::MAX)
        .min(MAX_RESULT_ROWS)
        .saturating_add(1);
    let mut skipped = 0usize;
    let mut matched = Vec::new();
    db.scan_each(&schema.name, 64, |row, _| {
        let hit = match filter {
            Some(expr) => passes(expr, schema, &row)?,
            None => true,
        };
        if hit {
            if skipped < offset {
                skipped += 1;
            } else {
                matched.push(row);
            }
        }
        Ok(matched.len() < keep)
    })?;
    Ok(matched)
}

fn matching_rows_top(
    db: &Database,
    schema: &Schema,
    filter: &Option<Expr>,
    index: usize,
    descending: bool,
    keep: usize,
) -> Result<Vec<Vec<Value>>> {
    if let Some(expr) = filter {
        check_columns(expr, schema)?;
    }
    let trim_at = keep.saturating_mul(2).max(64);
    let mut seq = 0usize;
    let mut buffer: Vec<(usize, Vec<Value>)> = Vec::new();
    db.scan_each(&schema.name, 64, |row, _| {
        let hit = match filter {
            Some(expr) => passes(expr, schema, &row)?,
            None => true,
        };
        if hit {
            buffer.push((seq, row));
            seq += 1;
            if buffer.len() >= trim_at {
                trim_top(&mut buffer, index, descending, keep);
            }
        }
        Ok(true)
    })?;
    trim_top(&mut buffer, index, descending, keep);
    Ok(buffer.into_iter().map(|(_, row)| row).collect())
}

fn trim_top(buffer: &mut Vec<(usize, Vec<Value>)>, index: usize, descending: bool, keep: usize) {
    buffer.sort_by(|a, b| {
        let ordering = a.1[index].compare(&b.1[index]);
        let ordering = if descending {
            ordering.reverse()
        } else {
            ordering
        };
        ordering.then(a.0.cmp(&b.0))
    });
    buffer.truncate(keep);
}

fn distinct_select(
    db: &Database,
    schema: &Schema,
    names: &[String],
    filter: &Option<Expr>,
    order_by: &[(String, bool)],
    limit: Option<usize>,
    offset: usize,
    materialize: (usize, usize),
) -> Result<QueryResult> {
    let mut indexes = Vec::new();
    for name in names {
        indexes.push(column_position(schema, name)?);
    }
    if order_by.len() > 1 {
        return fail("SELECT DISTINCT takes one ORDER BY column");
    }
    let order = match order_by.first() {
        Some((name, descending)) => {
            let target = column_position(schema, name)?;
            match indexes.iter().position(|&i| i == target) {
                Some(p) => Some((p, *descending)),
                None => return fail("ORDER BY column must appear in the SELECT DISTINCT list"),
            }
        }
        None => None,
    };
    let found = matching_rows_limited(db, schema, filter, Some(materialize))?;
    let mut rows: Vec<Vec<crate::value::Value>> = found
        .into_iter()
        .map(|row| indexes.iter().map(|&i| row[i].clone()).collect())
        .collect();
    let keys: Vec<usize> = (0..indexes.len()).collect();
    rows.sort_by(|a, b| compare_keys(&keys, a, b));
    rows.dedup_by(|a, b| compare_keys(&keys, a, b) == std::cmp::Ordering::Equal);
    if let Some((p, descending)) = order {
        rows.sort_by(|a, b| {
            let ordering = a[p].compare(&b[p]);
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        });
    }
    rows.drain(..offset.min(rows.len()));
    let truncated = cap_rows(&mut rows, limit);
    Ok(QueryResult {
        columns: names.to_vec(),
        rows,
        affected: 0,
        truncated,
    })
}
