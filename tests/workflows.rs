mod common;

use axum::http::StatusCode;
use common::{assert_error_envelope, delete, fixture_home, get, json_request, send_json, test_app};
use serde_json::json;

#[test]
fn project_workflow_parameters_match_the_route_templates() {
    let spec: serde_json::Value = serde_json::from_str(include_str!("../openapi.json")).unwrap();
    for (suffix, method) in [("", "delete"), ("/run", "post")] {
        let path = format!("/projects/{{id}}/workflows/{{workflow_id}}{suffix}");
        let params = spec["paths"][&path][method]["parameters"]
            .as_array()
            .unwrap();
        let names: Vec<_> = params
            .iter()
            .map(|param| {
                let reference = param["$ref"].as_str().unwrap();
                let definition = spec.pointer(reference.strip_prefix('#').unwrap()).unwrap();
                assert_eq!(definition["in"], "path");
                assert_eq!(definition["required"], true);
                definition["name"].as_str().unwrap()
            })
            .collect();
        assert_eq!(names, ["id", "workflow_id"]);
    }
}

#[tokio::test]
async fn workflows_are_created_inside_a_project() {
    let (_directory, app) = test_app();

    // The retired flat routes explain where creation moved.
    let (status, listing) = send_json(&app, get("/workflows")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listing, json!([]));

    let (status, body) = send_json(
        &app,
        json_request("POST", "/workflows", &json!({"name": "x"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_error_envelope(&body, "invalid_request");

    // Creation through the project-scoped route.
    let home = fixture_home(&app).await;

    // Create a case first so the workflow can reference it.
    let (status, _) = send_json(
        &app,
        json_request(
            "POST",
            &format!("/projects/{home}/test_cases"),
            &json!({
                "testCaseId": "TC-001",
                "title": "Test case",
                "expectedResult": "It works"
            }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, created) = send_json(
        &app,
        json_request(
            "POST",
            &format!("/projects/{home}/workflows"),
            &json!({
                "name": "release-smoke",
                "steps": [{"testCaseId": "TC-001"}]
            }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(created["id"], "release-smoke.json");

    let (status, run) = send_json(
        &app,
        json_request(
            "POST",
            &format!("/projects/{home}/workflows/release-smoke.json/run"),
            &json!({"name":"smoke-run"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{run}");
    let (status, snapshot) = send_json(
        &app,
        get(&format!("/test_runs/{}", run["id"].as_str().unwrap())),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(snapshot["sourceWorkflowId"], "release-smoke.json");
    assert_eq!(snapshot["testCases"][0]["title"], "Test case");
    assert_eq!(snapshot["caseVersions"]["TC-001"], 1);

    // Listing through the project.
    let (status, listing) = send_json(&app, get(&format!("/projects/{home}/workflows"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listing, json!(["release-smoke.json"]));
}

#[tokio::test]
async fn workflows_support_the_full_crud_lifecycle() {
    let (_directory, app) = test_app();
    let home = fixture_home(&app).await;

    // Create a case first.
    let (status, _) = send_json(
        &app,
        json_request(
            "POST",
            &format!("/projects/{home}/test_cases"),
            &json!({
                "testCaseId": "TC-001",
                "title": "Test case",
                "expectedResult": "It works"
            }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Create
    let (status, created) = send_json(
        &app,
        json_request(
            "POST",
            &format!("/projects/{home}/workflows"),
            &json!({
                "name": "smoke",
                "steps": [{"testCaseId": "TC-001"}]
            }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["id"].as_str().unwrap();

    // Read
    let (status, stored) = send_json(&app, get(&format!("/workflows/{id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stored["name"], "smoke");

    // Update
    let (status, _updated) = send_json(
        &app,
        json_request(
            "PUT",
            &format!("/workflows/{id}"),
            &json!({"name": "smoke-v2"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // Read again to verify
    let (status, stored) = send_json(&app, get(&format!("/workflows/{id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(stored["name"], "smoke-v2");

    // Duplicate through the flat route, then delete the copy through it.
    let (status, duplicate) = send_json(
        &app,
        json_request(
            "POST",
            &format!("/workflows/{id}/duplicate"),
            &json!({"newId": "smoke-copy.json"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{duplicate}");
    let copy_id = duplicate["id"].as_str().unwrap();
    let (status, _) = send_json(&app, delete(&format!("/workflows/{copy_id}"))).await;
    assert_eq!(status, StatusCode::OK);

    // Materialise an empty workflow into a run from its project. The run
    // route needs the project snapshot and the provenance stamp even when the
    // plan has no steps.
    let (status, empty) = send_json(
        &app,
        json_request(
            "POST",
            &format!("/projects/{home}/workflows"),
            &json!({"name": "empty", "steps": []}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{empty}");
    let empty_id = empty["id"].as_str().unwrap();
    let (status, run) = send_json(
        &app,
        json_request(
            "POST",
            &format!("/projects/{home}/workflows/{empty_id}/run"),
            &json!({"name": "empty-run"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{run}");

    // Delete the empty workflow through the flat route.
    let (status, _) = send_json(&app, delete(&format!("/workflows/{empty_id}"))).await;
    assert_eq!(status, StatusCode::OK);

    // Delete through the project-scoped route
    let (status, _) = send_json(&app, delete(&format!("/projects/{home}/workflows/{id}"))).await;
    assert_eq!(status, StatusCode::OK);

    // Gone
    let (status, _) = send_json(&app, get(&format!("/workflows/{id}"))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn workflow_runs_expand_suites_once_and_keep_the_original_case_revision() {
    let (_directory, app) = test_app();
    let home = fixture_home(&app).await;
    let project = format!("/projects/{home}");
    let suite = json!({"suiteId":"smoke.json"});
    for (path, body) in [
        (format!("{project}/test_suites"), json!({"name":"smoke"})),
        (
            "/test_suites/smoke.json/test_cases".to_owned(),
            json!({"testCaseId":"TC-S","title":"Suite case","expectedResult":"OK"}),
        ),
        (
            format!("{project}/test_cases"),
            json!({"testCaseId":"TC-D","title":"Direct case","expectedResult":"OK"}),
        ),
        (
            format!("{project}/workflows"),
            json!({"name":"suite-only","steps":[suite]}),
        ),
        (
            format!("{project}/workflows"),
            json!({"name":"mixed","steps":[suite,{"testCaseId":"TC-D"},{"testCaseId":"TC-S"}]}),
        ),
        (
            format!("{project}/workflows/suite-only.json/run"),
            json!({"name":"suite-run"}),
        ),
        (
            format!("{project}/workflows/mixed.json/run"),
            json!({"name":"mixed-run"}),
        ),
    ] {
        let (status, response) = send_json(&app, json_request("POST", &path, &body)).await;
        assert_eq!(status, StatusCode::CREATED, "{path}: {response}");
    }
    let (status, response) = send_json(
        &app,
        json_request("PUT", "/test_cases/TC-S", &json!({"title":"Edited later"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{response}");
    for (name, expected) in [
        ("suite-run", vec!["TC-S"]),
        ("mixed-run", vec!["TC-S", "TC-D"]),
    ] {
        let (status, run) = send_json(&app, get(&format!("/test_runs/{name}.json"))).await;
        assert_eq!(status, StatusCode::OK);
        let cases = run["testCases"].as_array().unwrap();
        assert_eq!(
            cases
                .iter()
                .map(|case| case["testCaseId"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(cases[0]["title"], "Suite case");
        assert_eq!(run["testSuites"][0]["testCases"][0]["title"], "Suite case");
        assert_eq!(run["caseVersions"]["TC-S"], 1);
    }
}
