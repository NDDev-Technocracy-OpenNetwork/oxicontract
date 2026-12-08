use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::{
    ActionDefinition, Error, OrderConstraint, PersonalDataContract, PrivacyField, ResolvedRepoint,
    Store, StoreKind, TelemetryAction,
    error::invalid,
    predicate::{self, Predicate, identifier, table_name},
    redaction::{CompiledRedactor, IdentifierPatterns, KeyRules, Pattern, compile_patterns},
};

/// A checked contract. Artifact generation preserves its authored field order.
#[derive(Debug)]
pub struct ValidatedContract<'a> {
    pub(crate) source: &'a PersonalDataContract,
    pub(crate) fields: Vec<Field<'a>>,
    pub(crate) keys: KeyRules,
    patterns: Vec<Pattern>,
    identifier_patterns: IdentifierPatterns,
}

impl ValidatedContract<'_> {
    /// Builds a runtime redactor from these checked rules.
    #[must_use]
    pub fn redactor(&self) -> CompiledRedactor {
        CompiledRedactor::new(
            self.keys.clone(),
            self.patterns.clone(),
            self.identifier_patterns,
        )
    }
}

#[derive(Debug)]
pub(crate) struct Field<'a> {
    pub(crate) source: &'a PrivacyField,
    store: &'a Store,
    action: ActionDefinition,
    columns: BTreeSet<&'a str>,
    pub(crate) predicates: BTreeMap<&'a str, Predicate<'a>>,
    pub(crate) repoints: BTreeMap<&'a str, BTreeMap<String, ResolvedRepoint>>,
    pub(crate) pseudonym: Option<&'a str>,
}

pub(crate) fn validate(source: &PersonalDataContract) -> Result<ValidatedContract<'_>, Error> {
    if source.schema_version != 1 {
        return Err(Error::SchemaVersion(source.schema_version));
    }
    for (name, value) in [
        ("jurisdiction", &source.jurisdiction),
        ("legal_framework", &source.legal_framework),
        ("residency", &source.residency),
    ] {
        if value.trim().is_empty() {
            return Err(invalid(name, "a label is required"));
        }
    }

    let stores = validate_stores(source)?;
    let subjects = validate_subjects(source)?;
    for (name, target) in &source.repoint_targets {
        if !identifier(name)
            || target
                .placeholder
                .as_ref()
                .is_some_and(|value| value.trim().is_empty())
            || target
                .replaced_parameter
                .as_ref()
                .is_some_and(|value| !identifier(value))
        {
            return Err(invalid(name, "invalid repoint target or binding"));
        }
    }
    for name in source.erasure_actions.keys() {
        if !identifier(name) || builtin_action(name).is_some() {
            return Err(invalid(
                name,
                "custom actions need a unique identifier distinct from built-in actions",
            ));
        }
    }

    let keys = KeyRules::from_boundary(&source.telemetry_boundary)?;
    let patterns = compile_patterns(&source.telemetry_boundary.value_families)?;
    let identifier_patterns =
        IdentifierPatterns::compile(source.telemetry_boundary.identifier_heuristic)?;
    let mut ids = BTreeSet::new();
    let mut fields = Vec::with_capacity(source.fields.len());
    for field in &source.fields {
        if !identifier(&field.id) || !ids.insert(field.id.as_str()) {
            return Err(invalid(&field.id, "invalid or duplicate field ID"));
        }
        let Some(&store) = stores.get(field.store.as_str()) else {
            return Err(invalid(
                &field.id,
                format!("undeclared store {:?}", field.store),
            ));
        };
        fields.push(validate_field(source, field, store, &subjects, &keys)?);
    }

    verify_relationships(source, &fields)?;
    Ok(ValidatedContract {
        source,
        fields,
        keys,
        patterns,
        identifier_patterns,
    })
}

fn validate_stores(source: &PersonalDataContract) -> Result<BTreeMap<&str, &Store>, Error> {
    let mut stores = BTreeMap::new();
    for store in &source.stores {
        if !identifier(&store.id) || stores.insert(store.id.as_str(), store).is_some() {
            return Err(invalid(&store.id, "invalid or duplicate store ID"));
        }
        if let Some(schemas) = &store.allowed_schemas
            && (schemas.is_empty() || schemas.iter().any(|name| !identifier(name)))
        {
            return Err(invalid(
                &store.id,
                "allowed_schemas must contain valid schema names",
            ));
        }
        if let Some(suffix) = &store.object_key_column_suffix
            && (!identifier(suffix) || store.kind != StoreKind::ObjectStore)
        {
            return Err(invalid(
                &store.id,
                "an object key suffix must be an identifier on an object store",
            ));
        }
    }
    Ok(stores)
}

fn validate_subjects(
    source: &PersonalDataContract,
) -> Result<BTreeMap<&str, BTreeSet<&str>>, Error> {
    let mut subjects = BTreeMap::new();
    for (name, subject) in &source.subject_kinds {
        if !identifier(name) || subject.placeholder.trim().is_empty() {
            return Err(invalid(name, "invalid subject name or empty placeholder"));
        }
        let mut names = BTreeSet::new();
        for param in &subject.parameters {
            if !identifier(&param.name) || !names.insert(param.name.as_str()) {
                return Err(invalid(
                    name,
                    format!("invalid or duplicate subject parameter {:?}", param.name),
                ));
            }
        }
        if !names.contains(subject.own_identifier_param.as_str()) {
            return Err(invalid(
                name,
                "own_identifier_param must name a declared parameter",
            ));
        }
        subjects.insert(name.as_str(), names);
    }
    Ok(subjects)
}

fn builtin_action(name: &str) -> Option<ActionDefinition> {
    let (removes_rows, object_store_only) = match name {
        "delete_row" | "purge_after_retention" | "revoke_then_delete" => (true, false),
        "delete_objects" => (false, true),
        "null_immediately"
        | "replace_with_placeholder"
        | "anonymize_after_retention"
        | "redact_subject_pii_in_text"
        | "truncate_to_prefix" => (false, false),
        _ => return None,
    };
    Some(ActionDefinition {
        removes_rows,
        object_store_only,
    })
}

fn validate_field<'a>(
    source: &'a PersonalDataContract,
    field: &'a PrivacyField,
    store: &'a Store,
    subjects: &BTreeMap<&str, BTreeSet<&str>>,
    keys: &KeyRules,
) -> Result<Field<'a>, Error> {
    if !table_name(&field.table)
        || store.allowed_schemas.as_ref().is_some_and(|schemas| {
            !field
                .table
                .split_once('.')
                .is_some_and(|(schema, _)| schemas.iter().any(|name| name == schema))
        })
    {
        return Err(invalid(
            &field.id,
            "invalid table name or schema outside the store's allowed_schemas",
        ));
    }
    let mut columns = BTreeSet::new();
    for column in &field.columns {
        if !identifier(column) || !columns.insert(column.as_str()) {
            return Err(invalid(
                &field.id,
                format!("invalid or duplicate column {column:?}"),
            ));
        }
    }
    if columns.is_empty() {
        return Err(invalid(&field.id, "at least one column is required"));
    }
    for value in [
        &field.pii_class,
        &field.legal_basis,
        &field.residency,
        &field.export_policy,
    ] {
        if value.trim().is_empty() {
            return Err(invalid(
                &field.id,
                "pii_class, legal_basis, residency and export_policy require labels",
            ));
        }
    }

    let action = builtin_action(&field.erasure_action)
        .or_else(|| source.erasure_actions.get(&field.erasure_action).copied())
        .ok_or_else(|| {
            invalid(
                &field.id,
                format!("undeclared erasure action {:?}", field.erasure_action),
            )
        })?;
    if action.object_store_only && store.kind != StoreKind::ObjectStore {
        return Err(invalid(&field.id, "this action requires an object store"));
    }
    if field.matches.is_empty() && field.retention_days == 0 {
        return Err(invalid(
            &field.id,
            "a field without subject predicates needs positive retention_days",
        ));
    }
    if field
        .on_repoint_collision
        .as_ref()
        .is_some_and(|name| !identifier(name) || field.repoint.is_empty())
    {
        return Err(invalid(
            &field.id,
            "on_repoint_collision must name a handler on a repoint field",
        ));
    }
    if !field.repoint.is_empty() && (field.matches.is_empty() || action.removes_rows) {
        return Err(invalid(
            &field.id,
            "repoint needs a subject match and an action that keeps rows",
        ));
    }
    if field.erasure_action == "replace_with_placeholder" && field.repoint.is_empty() {
        return Err(invalid(
            &field.id,
            "replace_with_placeholder needs a repoint declaration",
        ));
    }
    if matches!(
        field.erasure_action.as_str(),
        "anonymize_after_retention" | "purge_after_retention"
    ) && field.retention_days == 0
    {
        return Err(invalid(
            &field.id,
            "this action needs positive retention_days",
        ));
    }

    let mut predicates = BTreeMap::new();
    let mut repoints = BTreeMap::new();
    for (name, text) in &field.matches {
        let allowed = subjects
            .get(name.as_str())
            .ok_or_else(|| invalid(&field.id, format!("undeclared subject kind {name:?}")))?;
        let predicate = predicate::parse(text, allowed)
            .map_err(|reason| invalid(&field.id, format!("match for {name:?}: {reason}")))?;
        predicates.insert(name.as_str(), predicate);
        repoints.insert(
            name.as_str(),
            resolve_repoints(source, field, &columns, name, allowed)?,
        );
    }
    let pseudonym = validate_pseudonym(source, field, &columns, &predicates, keys)?;
    Ok(Field {
        source: field,
        store,
        action,
        columns,
        predicates,
        repoints,
        pseudonym,
    })
}

fn resolve_repoints(
    source: &PersonalDataContract,
    field: &PrivacyField,
    columns: &BTreeSet<&str>,
    name: &str,
    allowed: &BTreeSet<&str>,
) -> Result<BTreeMap<String, ResolvedRepoint>, Error> {
    let subject = &source.subject_kinds[name];
    field
        .repoint
        .iter()
        .map(|(column, target)| {
            if !columns.contains(column.as_str()) {
                return Err(invalid(
                    &field.id,
                    format!("repoint column {column:?} is outside columns"),
                ));
            }
            let definition = source.repoint_targets.get(target);
            if definition.is_none() && target != name {
                return Err(invalid(
                    &field.id,
                    format!("undeclared repoint target {target:?} for {name:?}"),
                ));
            }
            let placeholder = definition
                .and_then(|v| v.placeholder.as_ref())
                .unwrap_or(&subject.placeholder);
            let parameter = definition
                .and_then(|v| v.replaced_parameter.as_ref())
                .unwrap_or(&subject.own_identifier_param);
            if !allowed.contains(parameter.as_str()) {
                return Err(invalid(
                    &field.id,
                    format!(
                        "target {target:?} replaces undeclared parameter {parameter:?} for {name:?}"
                    ),
                ));
            }
            Ok((
                column.clone(),
                ResolvedRepoint {
                    placeholder: placeholder.clone(),
                    replaced_parameter: parameter.clone(),
                },
            ))
        })
        .collect()
}

fn validate_pseudonym<'a>(
    source: &'a PersonalDataContract,
    field: &'a PrivacyField,
    columns: &BTreeSet<&'a str>,
    predicates: &BTreeMap<&str, Predicate<'_>>,
    keys: &KeyRules,
) -> Result<Option<&'a str>, Error> {
    if field.telemetry_action != TelemetryAction::Pseudonymize {
        if field.pseudonym_column.is_some() {
            return Err(invalid(
                &field.id,
                "pseudonym_column requires the pseudonymize action",
            ));
        }
        return Ok(None);
    }
    let mut links: BTreeSet<&str> = source
        .relations
        .pseudonym_references
        .iter()
        .filter(|reference| reference.table == field.table)
        .map(|reference| reference.link_column.as_str())
        .collect();
    if links.is_empty() {
        return Err(invalid(
            &field.id,
            "pseudonymize needs a pseudonym reference for the table",
        ));
    }
    links.extend(
        predicates
            .values()
            .flat_map(|predicate| predicate.columns.iter().copied()),
    );
    let pseudonym = match field.pseudonym_column.as_deref() {
        Some(column) if columns.contains(column) => column,
        Some(_) => {
            return Err(invalid(
                &field.id,
                "pseudonym_column must belong to columns",
            ));
        }
        None => {
            let visible: Vec<_> = columns
                .iter()
                .copied()
                .filter(|column| !keys.forbidden(column))
                .collect();
            match visible.as_slice() {
                [column] => *column,
                _ => {
                    return Err(invalid(
                        &field.id,
                        "declare one allowed, decoupled pseudonym_column",
                    ));
                }
            }
        }
    };
    if links.contains(pseudonym) || keys.forbidden(pseudonym) {
        return Err(invalid(
            &field.id,
            format!("pseudonym column {pseudonym:?} must be decoupled and allowed in telemetry"),
        ));
    }
    links.extend(
        columns
            .iter()
            .copied()
            .filter(|column| *column != pseudonym),
    );
    for column in links {
        if !keys.forbidden(column) {
            return Err(invalid(
                &field.id,
                format!("linking column {column:?} must be forbidden in telemetry"),
            ));
        }
    }
    Ok(Some(pseudonym))
}

type Edges = Vec<BTreeMap<usize, OrderConstraint>>;

fn verify_relationships(source: &PersonalDataContract, fields: &[Field<'_>]) -> Result<(), Error> {
    let mut graph = vec![BTreeMap::new(); fields.len()];
    let mut tables: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, field) in fields.iter().enumerate() {
        tables.entry(&field.source.table).or_default().push(index);
    }
    let relations = &source.relations;
    let table_fields = |table: &str| {
        tables.get(table).ok_or_else(|| {
            invalid(
                "relations",
                format!("table {table:?} has no declared fields"),
            )
        })
    };

    let reference_fields = |table: &str, reason| -> Result<Vec<usize>, Error> {
        let all = table_fields(table)?;
        let eligible: Vec<_> = all
            .iter()
            .copied()
            .filter(|&index| {
                let kind = fields[index].store.kind;
                match reason {
                    OrderConstraint::ForeignKey => kind == StoreKind::Relational,
                    _ => kind != StoreKind::ObjectStore,
                }
            })
            .collect();
        if eligible.is_empty() {
            return match reason {
                OrderConstraint::ForeignKey => {
                    Err(invalid(table, "foreign keys require relational fields"))
                }
                _ => Ok(all.clone()),
            };
        }
        Ok(eligible)
    };
    for (entries, reason) in [
        (&relations.foreign_keys, OrderConstraint::ForeignKey),
        (
            &relations.logical_references,
            OrderConstraint::LogicalReference,
        ),
    ] {
        for relation in entries {
            let child = reference_fields(&relation.child, reason)?;
            let parent = reference_fields(&relation.parent, reason)?;
            for before in child {
                for &after in &parent {
                    graph[before].entry(after).or_insert(reason);
                }
            }
        }
    }
    for table in &relations.allow_mixed_row_actions {
        table_fields(table)?;
    }
    for reference in &relations.pseudonym_references {
        table_fields(&reference.table)?;
        if !identifier(&reference.link_column) {
            return Err(invalid(
                &reference.table,
                "pseudonym reference needs a valid link column",
            ));
        }
    }
    for pair in &relations.distinct_column_pairs {
        let indices = table_fields(&pair.table)?;
        if !identifier(&pair.first_column)
            || !identifier(&pair.second_column)
            || pair.first_column == pair.second_column
        {
            return Err(invalid(
                &pair.table,
                "distinct_column_pairs needs two different valid column names",
            ));
        }
        for (offset, &index) in indices.iter().enumerate() {
            let field = &fields[index];
            verify_collision(field, field, &pair.first_column, &pair.second_column)?;
            for &other in &indices[..offset] {
                if fields[other].store.id == field.store.id {
                    verify_collision(
                        &fields[other],
                        field,
                        &pair.first_column,
                        &pair.second_column,
                    )?;
                    verify_collision(
                        &fields[other],
                        field,
                        &pair.second_column,
                        &pair.first_column,
                    )?;
                }
            }
        }
    }

    for (table, indices) in tables {
        let allow_mixed = relations
            .allow_mixed_row_actions
            .iter()
            .any(|name| name == table);
        for (offset, &left) in indices.iter().enumerate() {
            for &right in &indices[offset + 1..] {
                let first = &fields[left];
                let second = &fields[right];
                if first.store.id == second.store.id {
                    if first.store.kind == StoreKind::Relational {
                        verify_coupled(first, second, allow_mixed)?;
                    }
                    add_read_edge(&mut graph, left, right, first, second);
                    add_read_edge(&mut graph, right, left, second, first);
                }
                add_object_edge(&mut graph, left, right, first, second);
                add_object_edge(&mut graph, right, left, second, first);
            }
        }
    }
    verify_order(&graph, fields)
}

fn verify_collision(first: &Field<'_>, second: &Field<'_>, a: &str, b: &str) -> Result<(), Error> {
    if second.source.on_repoint_collision.is_some() {
        return Ok(());
    }
    for (subject, targets) in &first.repoints {
        if let Some(left) = targets.get(a)
            && let Some(right) = second
                .repoints
                .get(subject)
                .and_then(|targets| targets.get(b))
            && left.placeholder == right.placeholder
        {
            return Err(invalid(
                &second.source.id,
                format!(
                    "fields {:?} and {:?} repoint distinct columns {a:?} and {b:?} to the same placeholder for {subject:?}; add on_repoint_collision",
                    first.source.id, second.source.id
                ),
            ));
        }
    }
    Ok(())
}

fn verify_coupled(first: &Field<'_>, second: &Field<'_>, allow_mixed: bool) -> Result<(), Error> {
    if first.action.removes_rows != second.action.removes_rows && !allow_mixed {
        return Err(invalid(
            &second.source.id,
            format!(
                "row-removing and row-keeping actions conflict with field {:?}",
                first.source.id
            ),
        ));
    }
    if !first.columns.is_disjoint(&second.columns)
        && (first.columns != second.columns
            || first.source.matches != second.source.matches
            || first.source.erasure_action != second.source.erasure_action
            || first.source.retention_days != second.source.retention_days
            || first.repoints != second.repoints
            || first.source.on_repoint_collision != second.source.on_repoint_collision)
    {
        return Err(invalid(
            &second.source.id,
            format!(
                "coupled columns must act on the same columns and rows with the same action as field {:?}",
                first.source.id
            ),
        ));
    }
    Ok(())
}

fn add_read_edge(
    graph: &mut Edges,
    from: usize,
    to: usize,
    reader: &Field<'_>,
    writer: &Field<'_>,
) {
    if reader.predicates.values().any(|predicate| {
        writer
            .source
            .repoint
            .keys()
            .any(|column| predicate.columns.contains(column.as_str()))
    }) {
        graph[from]
            .entry(to)
            .or_insert(OrderConstraint::ReadBeforeRepoint);
    }
}

fn add_object_edge(graph: &mut Edges, from: usize, to: usize, object: &Field<'_>, row: &Field<'_>) {
    if object.store.kind == StoreKind::ObjectStore
        && row.store.kind == StoreKind::Relational
        && (row.action.removes_rows
            || !object.columns.is_disjoint(&row.columns)
            || object
                .store
                .object_key_column_suffix
                .as_ref()
                .is_some_and(|suffix| row.columns.iter().any(|column| column.ends_with(suffix))))
    {
        graph[from].entry(to).or_insert(OrderConstraint::ObjectKey);
    }
}

fn verify_order(graph: &Edges, fields: &[Field<'_>]) -> Result<(), Error> {
    let mut indegree = vec![0usize; graph.len()];
    let mut incoming = vec![Vec::new(); graph.len()];
    for (from, edges) in graph.iter().enumerate() {
        for &to in edges.keys() {
            indegree[to] += 1;
            incoming[to].push(from);
        }
    }
    let mut ready: VecDeque<_> = (0..graph.len()).filter(|&i| indegree[i] == 0).collect();
    while let Some(before) = ready.pop_front() {
        for &after in graph[before].keys() {
            indegree[after] -= 1;
            if indegree[after] == 0 {
                ready.push_back(after);
            }
        }
    }
    if let Some(mut node) = indegree.iter().position(|&degree| degree != 0) {
        let mut path = Vec::new();
        let mut seen = BTreeMap::new();
        loop {
            if let Some(&start) = seen.get(&node) {
                let fields = std::iter::once(node)
                    .chain(path[start..].iter().rev().copied())
                    .map(|index| fields[index].source.id.clone())
                    .collect();
                return Err(Error::Cycle { fields });
            }
            seen.insert(node, path.len());
            path.push(node);
            let Some(previous) = incoming[node]
                .iter()
                .copied()
                .find(|&index| indegree[index] != 0)
            else {
                break;
            };
            node = previous;
        }
        return Err(Error::Cycle {
            fields: path
                .into_iter()
                .map(|index| fields[index].source.id.clone())
                .collect(),
        });
    }
    for (before, edges) in graph.iter().enumerate() {
        if let Some((&after, &constraint)) = edges.range(..before).next() {
            return Err(Error::Order {
                before: fields[before].source.id.clone(),
                after: fields[after].source.id.clone(),
                constraint,
            });
        }
    }
    Ok(())
}
