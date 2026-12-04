//! The crate follows the package rules.

const DIR: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn runtime_dependencies_follow_the_policy() {
    testing_for_rust_laravel::deps::assert_runtime_deps_allowed(DIR, &["async-trait"]);
}

#[test]
fn the_manifest_keeps_the_package_rules() {
    testing_for_rust_laravel::manifest::assert_manifest_conforms(DIR);
}

#[test]
fn reports_carry_no_class_names() {
    let golden = testing_for_rust_laravel::goldens::json(DIR, "contract/analytics.json");
    for case in golden["cases"].as_array().unwrap() {
        // A run with no trades and no metrics prints `[]`: nothing to check there.
        if let Some(report) = case["value"].as_str().filter(|report| report.len() > 2) {
            testing_for_rust_laravel::json::assert_no_class_names(&serde_json::from_str(report).unwrap());
        }
    }
}

#[test]
fn the_manager_reaches_every_action() {
    testing_for_rust_laravel::api::assert_manager_reaches_every_action(DIR, 1);
}
