use serde_json::Value;
use unicode_width::UnicodeWidthStr;

#[derive(Debug)]
pub struct Node {
    pub key: Option<String>,
    pub pointer: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub depth: usize,
    pub line: usize,
    pub end_line: usize,
    pub comma: bool,
}

pub struct Document {
    pub value: Value,
    pub nodes: Vec<Node>,
    pub lines: usize,
}

impl Document {
    pub fn new(value: Value) -> Self {
        let mut nodes = Vec::new();
        let mut line = 1;
        Self::visit(
            &value,
            None,
            String::new(),
            None,
            0,
            false,
            &mut line,
            &mut nodes,
        );
        Self {
            value,
            nodes,
            lines: line,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn visit(
        value: &Value,
        key: Option<String>,
        pointer: String,
        parent: Option<usize>,
        depth: usize,
        comma: bool,
        line: &mut usize,
        nodes: &mut Vec<Node>,
    ) -> usize {
        let id = nodes.len();
        nodes.push(Node {
            key,
            pointer: pointer.clone(),
            parent,
            children: vec![],
            depth,
            line: *line,
            end_line: *line,
            comma,
        });
        let children: Vec<_> = match value {
            Value::Object(map) => map
                .iter()
                .map(|(k, v)| (Some(k.clone()), k.clone(), v))
                .collect(),
            Value::Array(items) => items
                .iter()
                .enumerate()
                .map(|(i, v)| (None, i.to_string(), v))
                .collect(),
            _ => vec![],
        };
        let len = children.len();
        for (i, (key, token, child)) in children.into_iter().enumerate() {
            *line += 1;
            let escaped = token.replace('~', "~0").replace('/', "~1");
            let child_id = Self::visit(
                child,
                key,
                format!("{pointer}/{escaped}"),
                Some(id),
                depth + 1,
                i + 1 < len,
                line,
                nodes,
            );
            nodes[id].children.push(child_id);
        }
        if len > 0 {
            *line += 1;
        }
        nodes[id].end_line = *line;
        id
    }

    pub fn value(&self, id: usize) -> &Value {
        self.value
            .pointer(&self.nodes[id].pointer)
            .expect("indexed JSON pointer")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub id: usize,
    pub closing: bool,
}

pub fn visible_rows(doc: &Document, collapsed: &std::collections::HashSet<usize>) -> Vec<TreeRow> {
    fn walk(
        doc: &Document,
        collapsed: &std::collections::HashSet<usize>,
        id: usize,
        rows: &mut Vec<TreeRow>,
    ) {
        rows.push(TreeRow { id, closing: false });
        if !collapsed.contains(&id) && !doc.nodes[id].children.is_empty() {
            for child in &doc.nodes[id].children {
                walk(doc, collapsed, *child, rows);
            }
            rows.push(TreeRow { id, closing: true });
        }
    }
    let mut rows = vec![];
    walk(doc, collapsed, 0, &mut rows);
    rows
}

pub struct TableData {
    pub headers: Vec<String>,
    pub sub_headers: Vec<Option<Vec<String>>>,
    pub rows: Vec<Vec<String>>,
    pub node_ids: Vec<usize>,
    pub leaf_headers: Vec<Option<String>>,
    pub widths: Vec<usize>,
    pub header_widths: Vec<usize>,
}

#[derive(Clone)]
enum PathSegment {
    Key(String),
    Index(usize),
}

#[derive(Clone)]
struct ColumnPath {
    label: String,
    segments: Vec<PathSegment>,
}

fn expand_paths(
    values: &[Option<&Value>],
    label: String,
    segments: Vec<PathSegment>,
    depth: usize,
    columns: &mut Vec<ColumnPath>,
) {
    let present: Vec<&Value> = values
        .iter()
        .filter_map(|value| *value)
        .filter(|value| !value.is_null())
        .collect();
    if depth == 0 || present.is_empty() {
        columns.push(ColumnPath { label, segments });
        return;
    }

    if present.iter().all(|value| value.is_object())
        && present
            .iter()
            .all(|value| !value.as_object().unwrap().is_empty())
    {
        let mut keys = Vec::new();
        for value in &present {
            for key in value.as_object().unwrap().keys() {
                if !keys.contains(key) {
                    keys.push(key.clone());
                }
            }
        }
        for key in keys {
            let mut child_segments = segments.clone();
            child_segments.push(PathSegment::Key(key.clone()));
            let child_values = values
                .iter()
                .map(|value| value.and_then(|value| value.get(&key)))
                .collect::<Vec<_>>();
            let child_label = if label.is_empty() {
                key
            } else {
                format!("{label}.{key}")
            };
            expand_paths(
                &child_values,
                child_label,
                child_segments,
                depth - 1,
                columns,
            );
        }
        return;
    }

    if present.iter().all(|value| value.is_array())
        && present
            .iter()
            .all(|value| !value.as_array().unwrap().is_empty())
    {
        let length = present
            .iter()
            .map(|value| value.as_array().unwrap().len())
            .max()
            .unwrap();
        for index in 0..length {
            let mut child_segments = segments.clone();
            child_segments.push(PathSegment::Index(index));
            let child_values = values
                .iter()
                .map(|value| value.and_then(|value| value.get(index)))
                .collect::<Vec<_>>();
            expand_paths(
                &child_values,
                format!("{label}[{index}]"),
                child_segments,
                depth - 1,
                columns,
            );
        }
        return;
    }

    columns.push(ColumnPath { label, segments });
}

fn lookup_path<'a>(value: &'a Value, segments: &[PathSegment]) -> Option<&'a Value> {
    let mut current = value;
    for segment in segments {
        current = match (segment, current) {
            (_, Value::Null) => return Some(current),
            (PathSegment::Key(key), Value::Object(map)) => map.get(key)?,
            (PathSegment::Index(index), Value::Array(items)) => items.get(*index)?,
            _ => return Some(current),
        };
    }
    Some(current)
}

impl TableData {
    pub fn new(doc: &Document, id: usize) -> Self {
        let node = &doc.nodes[id];
        match doc.value(id) {
            Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => {
                let mut keys = Vec::new();
                for item in items {
                    for key in item.as_object().unwrap().keys() {
                        if !keys.contains(key) {
                            keys.push(key.clone());
                        }
                    }
                }
                // A value column makes arrays of empty objects inspectable too.
                if keys.is_empty() {
                    return Self::values(doc, id, "Index");
                }
                let sub_headers: Vec<Option<Vec<String>>> =
                    keys.iter().map(|key| sub_columns(items, key)).collect();
                let rows = items
                    .iter()
                    .map(|item| {
                        let mut cells = Vec::new();
                        for (key, sub) in keys.iter().zip(&sub_headers) {
                            match (item.get(key), sub) {
                                (Some(Value::Object(map)), Some(sub_keys)) => {
                                    for sub_key in sub_keys {
                                        cells.push(
                                            map.get(sub_key)
                                                .map(Value::to_string)
                                                .unwrap_or_else(|| "—".into()),
                                        );
                                    }
                                }
                                (_, Some(sub_keys)) => {
                                    cells.extend(std::iter::repeat_n(
                                        "—".to_string(),
                                        sub_keys.len(),
                                    ));
                                }
                                (Some(value), None) => cells.push(value.to_string()),
                                (None, None) => cells.push("—".into()),
                            }
                        }
                        cells
                    })
                    .collect();
                Self::with_layout(keys, sub_headers, rows, node.children.clone())
            }
            Value::Object(_) => Self::values(doc, id, "Key"),
            Value::Array(_) => Self::values(doc, id, "Index"),
            value => Self::with_layout(
                vec!["Value".into()],
                vec![None],
                vec![vec![value.to_string()]],
                vec![id],
            ),
        }
    }

    pub fn at_depth(doc: &Document, id: usize, depth: usize) -> Self {
        match doc.value(id) {
            Value::Array(items) if !items.is_empty() && items.iter().all(Value::is_object) => {
                if depth <= 1 {
                    return Self::new(doc, id);
                }
                let mut keys = Vec::new();
                for item in items {
                    for key in item.as_object().unwrap().keys() {
                        if !keys.contains(key) {
                            keys.push(key.clone());
                        }
                    }
                }
                if keys.is_empty() {
                    return Self::values(doc, id, "Index");
                }

                let mut columns = Vec::new();
                for key in keys {
                    let values = items.iter().map(|item| item.get(&key)).collect::<Vec<_>>();
                    expand_paths(
                        &values,
                        key.clone(),
                        vec![PathSegment::Key(key)],
                        depth - 1,
                        &mut columns,
                    );
                }
                let rows = items
                    .iter()
                    .map(|item| {
                        columns
                            .iter()
                            .map(|column| {
                                lookup_path(item, &column.segments)
                                    .map(Value::to_string)
                                    .unwrap_or_else(|| "—".into())
                            })
                            .collect()
                    })
                    .collect();
                Self::with_layout(
                    columns.iter().map(|column| column.label.clone()).collect(),
                    vec![None; columns.len()],
                    rows,
                    doc.nodes[id].children.clone(),
                )
            }
            Value::Object(_) => Self::values(doc, id, "Key"),
            Value::Array(_) => Self::values(doc, id, "Index"),
            value => Self::with_layout(
                vec!["Value".into()],
                vec![None],
                vec![vec![value.to_string()]],
                vec![id],
            ),
        }
    }

    fn values(doc: &Document, id: usize, label: &str) -> Self {
        let node_ids = doc.nodes[id].children.clone();
        let rows = node_ids
            .iter()
            .enumerate()
            .map(|(index, child)| {
                let key = doc.nodes[*child]
                    .key
                    .as_ref()
                    .map(|s| serde_json::to_string(s).unwrap())
                    .unwrap_or_else(|| index.to_string());
                vec![key, doc.value(*child).to_string()]
            })
            .collect();
        Self::with_layout(
            vec![label.into(), "Value".into()],
            vec![None, None],
            rows,
            node_ids,
        )
    }

    fn with_layout(
        headers: Vec<String>,
        sub_headers: Vec<Option<Vec<String>>>,
        rows: Vec<Vec<String>>,
        node_ids: Vec<usize>,
    ) -> Self {
        let header_names: Vec<_> = headers
            .iter()
            .map(|name| name.escape_debug().to_string())
            .collect();
        let mut leaf_headers = Vec::new();
        let mut widths = Vec::new();
        for (name, sub) in header_names.iter().zip(&sub_headers) {
            if let Some(keys) = sub {
                for key in keys {
                    let key = key.escape_debug().to_string();
                    widths.push(key.width().max(5));
                    leaf_headers.push(Some(key));
                }
            } else {
                widths.push(name.width().max(5));
                leaf_headers.push(None);
            }
        }
        for row in &rows {
            for (width, cell) in widths.iter_mut().zip(row) {
                *width = (*width).max(cell.width());
            }
        }
        let mut header_widths = Vec::with_capacity(headers.len());
        let mut leaf = 0;
        for (name, sub) in header_names.iter().zip(&sub_headers) {
            let count = sub.as_ref().map_or(1, Vec::len);
            let span = widths[leaf..leaf + count].iter().sum::<usize>() + 3 * (count - 1);
            // Grow the final leaf so the parent, children, divider and values
            // share a boundary even when the parent name is the widest label.
            widths[leaf + count - 1] += name.width().saturating_sub(span);
            header_widths.push(span.max(name.width()));
            leaf += count;
        }
        Self {
            headers: header_names,
            sub_headers,
            rows,
            node_ids,
            leaf_headers,
            widths,
            header_widths,
        }
    }

    /// True when at least one column is broken out into nested sub-columns,
    /// which adds a second header row to the table.
    pub fn has_sub_headers(&self) -> bool {
        self.sub_headers.iter().any(Option::is_some)
    }
}

/// The keys of a flat object (`{}` whose values are all leaf values: scalars,
/// null, or empty containers), or `None` for anything multi-level, empty, or
/// non-object.
fn flat_object_keys(value: &Value) -> Option<Vec<String>> {
    let Value::Object(map) = value else {
        return None;
    };
    if map.is_empty() || map.values().any(|v| !is_flat_leaf(v)) {
        return None;
    }
    Some(map.keys().cloned().collect())
}

/// A value with no nested structure of its own: scalars and null, plus empty
/// arrays and objects.
fn is_flat_leaf(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => true,
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
    }
}

/// When every non-null value present for `key` across `items` is a flat object
/// with the same keys, return those keys so the column can be broken out.
/// Missing or null values are tolerated and render as `—`; any scalar,
/// multi-level, or differing shape keeps the column whole.
fn sub_columns(items: &[Value], key: &str) -> Option<Vec<String>> {
    let mut keys: Option<Vec<String>> = None;
    for item in items {
        let Some(value) = item.get(key) else {
            continue;
        };
        if value.is_null() {
            continue;
        }
        let current = flat_object_keys(value)?;
        match &keys {
            None => keys = Some(current),
            Some(existing) if existing != &current => return None,
            Some(_) => {}
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn mismatched_fields_example_preserves_missing_null_and_nested_shapes() {
        let doc = Document::new(
            serde_json::from_str(include_str!("../examples/mismatched-fields.json")).unwrap(),
        );
        let table = |name: &str| {
            let id = doc
                .nodes
                .iter()
                .position(|node| node.pointer == format!("/{name}"))
                .unwrap();
            TableData::new(&doc, id)
        };
        let top = table("top_level_fields");
        assert_eq!(top.headers, ["name", "age", "city", "active"]);
        assert_eq!(
            top.rows,
            vec![
                vec!["\"Ada\"", "36", "—", "—"],
                vec!["\"Ben\"", "—", "\"London\"", "—"],
                vec!["\"Cy\"", "null", "—", "true"],
            ]
        );
        let grouped = table("grouped_fields");
        assert_eq!(
            grouped.sub_headers,
            [None, Some(vec!["email".into(), "city".into()])]
        );
        assert_eq!(
            grouped.rows,
            vec![
                vec!["\"Ada\"", "\"ada@example.test\"", "null"],
                vec!["\"Ben\"", "\"ben@example.test\"", "\"London\""],
                vec!["\"Cy\"", "—", "—"],
                vec!["\"Dee\"", "—", "—"],
            ]
        );
        for name in [
            "nested_mismatches",
            "reordered_nested_fields",
            "empty_nested_objects",
            "mixed_field_types",
        ] {
            let actual = table(name);
            let field = if name == "mixed_field_types" {
                "value"
            } else {
                "contact"
            };
            assert_eq!(actual.headers, ["name", field]);
            assert!(!actual.has_sub_headers(), "{name}");
            for (row, source) in actual.rows.iter().zip(doc.value[name].as_array().unwrap()) {
                assert_eq!(
                    row[1],
                    source
                        .get(field)
                        .map(Value::to_string)
                        .unwrap_or_else(|| "—".into()),
                    "{name}"
                );
            }
        }
        assert_eq!(table("nested_mismatches").rows[3][1], "null");
        assert_eq!(table("nested_mismatches").rows[4][1], "—");
        let mixed = table("mixed_field_types");
        assert_eq!(
            mixed
                .rows
                .iter()
                .map(|row| row[1].as_str())
                .collect::<Vec<_>>(),
            [
                "{\"code\":7}",
                "\"pending\"",
                "0",
                "false",
                "\"\"",
                "null",
                "—",
                "[1,2]",
                "{\"nested\":{\"code\":9}}",
                "[]",
                "{}",
                "\"—\"",
            ]
        );
        for name in ["mixed_array", "empty_objects"] {
            let actual = table(name);
            assert_eq!(actual.headers, ["Index", "Value"]);
            let source = doc.value[name].as_array().unwrap();
            assert_eq!(actual.rows.len(), source.len());
            for (index, (row, value)) in actual.rows.iter().zip(source).enumerate() {
                assert_eq!(row, &[index.to_string(), value.to_string()]);
                assert_eq!(doc.value(actual.node_ids[index]), value);
            }
        }
    }

    #[test]
    fn stable_lines_depth_and_pointer_escaping() {
        let doc = Document::new(json!({"a/b~": [1, {"x": true}], "empty": {}}));
        assert_eq!(
            doc.lines,
            serde_json::to_string_pretty(&doc.value)
                .unwrap()
                .lines()
                .count()
        );
        let nested = doc
            .nodes
            .iter()
            .position(|n| n.pointer == "/a~1b~0/1/x")
            .unwrap();
        assert_eq!(doc.value(nested), &json!(true));
        assert_eq!(doc.nodes[nested].depth, 3);
        let child = doc.nodes[0].children[0];
        let rows = visible_rows(&doc, &HashSet::from([child]));
        assert!(!rows.iter().any(|r| r.id == nested));
        let sibling = *doc.nodes[0].children.last().unwrap();
        assert_eq!(doc.nodes[sibling].line, 8);
    }

    #[test]
    fn expanded_demo_tables_keep_rows_inspectable_and_group_boundaries_aligned() {
        let doc =
            Document::new(serde_json::from_str(include_str!("../examples/demo.json")).unwrap());
        for (name, expected_rows) in [
            ("wide_services", 12),
            ("long_jobs", 64),
            ("grouped_headers", 5),
            ("long_values", 6),
            ("users", 3),
            ("mixed", 4),
        ] {
            let id = doc
                .nodes
                .iter()
                .position(|node| node.key.as_deref() == Some(name))
                .unwrap();
            let table = TableData::new(&doc, id);
            assert_eq!(table.rows.len(), expected_rows, "{name}");
            let items = doc.value(id).as_array().unwrap();
            for ((cells, node_id), item) in table.rows.iter().zip(&table.node_ids).zip(items) {
                assert_eq!(doc.value(*node_id), item, "inspect row of {name}");
                let mut expected_cells = Vec::new();
                if name == "mixed" {
                    assert_eq!(cells[1], item.to_string());
                } else {
                    for (header, sub) in table.headers.iter().zip(&table.sub_headers) {
                        if let Some(keys) = sub {
                            for key in keys {
                                expected_cells.push(
                                    item.get(header)
                                        .and_then(|value| value.get(key))
                                        .map(Value::to_string)
                                        .unwrap_or_else(|| "—".into()),
                                );
                            }
                        } else {
                            expected_cells.push(
                                item.get(header)
                                    .map(Value::to_string)
                                    .unwrap_or_else(|| "—".into()),
                            );
                        }
                    }
                    assert_eq!(*cells, expected_cells, "table values of {name}");
                }
            }
            let mut leaf = 0;
            for ((header, sub), width) in table
                .headers
                .iter()
                .zip(&table.sub_headers)
                .zip(&table.header_widths)
            {
                let count = sub.as_ref().map_or(1, Vec::len);
                assert_eq!(
                    *width,
                    table.widths[leaf..leaf + count].iter().sum::<usize>() + 3 * (count - 1)
                );
                assert!(*width >= header.width());
                leaf += count;
            }
            if name == "wide_services" {
                assert!(table.headers.len() >= 18);
                for group in ["resources", "latency_ms"] {
                    let column = table
                        .headers
                        .iter()
                        .position(|header| header == group)
                        .unwrap();
                    assert!(table.sub_headers[column].is_some());
                }
                let incident = table
                    .headers
                    .iter()
                    .position(|header| header == "incident_reference")
                    .unwrap();
                let leaf = table.sub_headers[..incident]
                    .iter()
                    .map(|sub| sub.as_ref().map_or(1, Vec::len))
                    .sum::<usize>();
                assert_eq!(table.rows[0][leaf], "—");
                assert_eq!(table.rows[11][leaf], "\"INC-2048\"");
            }
            if name == "grouped_headers" {
                assert!(table.sub_headers.iter().filter(|sub| sub.is_some()).count() >= 2);
            }
            if name == "long_jobs" {
                assert_eq!(
                    doc.value(*table.node_ids.last().unwrap())["job_id"],
                    "JOB-0064"
                );
            }
            if name == "long_values" {
                let description = table
                    .headers
                    .iter()
                    .position(|header| header == "description")
                    .unwrap();
                let leaf = table.sub_headers[..description]
                    .iter()
                    .map(|sub| sub.as_ref().map_or(1, Vec::len))
                    .sum::<usize>();
                assert!(table.widths[leaf] > 2_000);
                assert!(table.rows[2][leaf].width() < 100);
            }
        }
    }

    #[test]
    fn tables_union_columns_and_keep_nested_json() {
        let doc = Document::new(json!([{"a": {"x": [1,2]}}, {"b": null, "a": "ok"}]));
        let table = TableData::new(&doc, 0);
        assert_eq!(table.headers, ["a", "b"]);
        assert_eq!(table.rows[0], ["{\"x\":[1,2]}", "—"]);
        assert_eq!(table.rows[1], ["\"ok\"", "null"]);
    }

    #[test]
    fn table_handles_mixed_empty_and_scalar_values() {
        for input in ["[]", "{}", "null", "[{},{}]", "[1,{},[true]]"] {
            let doc = Document::new(serde_json::from_str(input).unwrap());
            let table = TableData::new(&doc, 0);
            assert_eq!(table.rows.len(), table.node_ids.len());
            assert!(table.rows.iter().all(|r| r.len() == table.headers.len()));
        }
    }

    #[test]
    fn table_breaks_out_matching_flat_objects_into_sub_columns() {
        let doc = Document::new(json!([
            {"name": "Ada", "addr": {"city": "London", "zip": "SW1"}},
            {"name": "Grace", "addr": {"city": "NYC", "zip": "10001"}}
        ]));
        let table = TableData::new(&doc, 0);
        assert_eq!(table.headers, ["name", "addr"]);
        assert_eq!(table.sub_headers[0], None);
        assert_eq!(
            table.sub_headers[1],
            Some(vec!["city".into(), "zip".into()])
        );
        assert!(table.has_sub_headers());
        assert_eq!(table.rows[0], ["\"Ada\"", "\"London\"", "\"SW1\""]);
        assert_eq!(table.rows[1], ["\"Grace\"", "\"NYC\"", "\"10001\""]);
    }

    #[test]
    fn table_breakout_tolerates_missing_values_and_scalar_columns() {
        let doc = Document::new(json!([
            {"a": {"x": 1, "y": 2}, "b": true},
            {"a": {"x": 3, "y": 4}},
            {"b": null}
        ]));
        let table = TableData::new(&doc, 0);
        assert_eq!(table.headers, ["a", "b"]);
        assert_eq!(table.sub_headers[0], Some(vec!["x".into(), "y".into()]));
        assert_eq!(table.sub_headers[1], None);
        assert_eq!(table.rows[0], ["1", "2", "true"]);
        assert_eq!(table.rows[1], ["3", "4", "—"]);
        assert_eq!(table.rows[2], ["—", "—", "null"]);
    }

    #[test]
    fn table_keeps_columns_whole_when_nested_keys_differ_or_are_deep() {
        for input in [
            json!([{"a": {"x": 1}}, {"a": {"y": 2}}]),
            json!([{"a": {"x": {"deep": 1}}}, {"a": {"x": {"deep": 2}}}]),
            json!([{"a": {}}, {"a": {}}]),
        ] {
            let doc = Document::new(input);
            let table = TableData::new(&doc, 0);
            assert_eq!(table.sub_headers, [None]);
            assert!(table.rows.iter().all(|r| r.len() == table.headers.len()));
        }
    }

    #[test]
    fn table_breakout_treats_null_and_empty_containers_as_leaves() {
        let doc = Document::new(json!([
            {"identity": {"key": "other", "name": "Unknown", "runners_up": []}},
            {"identity": null}
        ]));
        let table = TableData::new(&doc, 0);
        assert_eq!(table.headers, ["identity"]);
        assert_eq!(
            table.sub_headers[0],
            Some(vec!["key".into(), "name".into(), "runners_up".into()])
        );
        assert_eq!(table.rows[0], ["\"other\"", "\"Unknown\"", "[]"]);
        assert_eq!(table.rows[1], ["—", "—", "—"]);
    }
}
