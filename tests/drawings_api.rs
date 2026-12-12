use app::actions::drawings::ALLOWED_TOOL_TYPES;
use app::models::{ChartDrawing, ChartLayout, Instrument, User};
use laravel::db;
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use serde_json::json;

fn sample_points() -> serde_json::Value {
    json!([
        { "time": 1_700_000_000_i64, "price": 95000.0 },
        { "time": 1_700_003_600_i64, "price": 96000.0 }
    ])
}

#[laravel::test]
async fn drawings_require_authentication(app: Application) -> laravel::Result<()> {
    let drawing_id = Uuid::new_v4();

    app.get("/api/v1/drawings?instrument_id=1").await.assert_status(401);
    app.post("/api/v1/drawings")
        .json(json!({ "instrument_id": 1, "tool_type": "trendline", "points": [] }))
        .await
        .assert_status(401);
    app.put(format!("/api/v1/drawings/{drawing_id}"))
        .json(json!({ "is_locked": true }))
        .await
        .assert_status(401);
    app.delete(format!("/api/v1/drawings/{drawing_id}"))
        .await
        .assert_status(401);
    app.delete("/api/v1/drawings?instrument_id=1").await.assert_status(401);

    Ok(())
}

#[laravel::test]
async fn drawings_create_and_list_by_layout_instrument_and_tool_type(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let other_instrument = Instrument::factory().binance().create().await?;
    let layout = ChartLayout::factory()
        .recycle(&user)
        .recycle(&instrument)
        .create()
        .await?;

    // Without a layout: style defaults to an empty object, locked false, visible true.
    let standalone_res = app
        .post("/api/v1/drawings")
        .acting_as(&user)
        .json(json!({
            "instrument_id": instrument.id,
            "tool_type": "trendline",
            "points": sample_points()
        }))
        .await;
    standalone_res
        .assert_status(201)
        .assert_json_path("success", true)
        .assert_json_path("data.layout_id", serde_json::Value::Null)
        .assert_json_path("data.style", json!({}))
        .assert_json_path("data.is_locked", false)
        .assert_json_path("data.is_visible", true);
    let standalone_body: serde_json::Value = serde_json::from_str(&standalone_res.text()).expect("json");
    let standalone_id = standalone_body["data"]["id"].as_str().expect("standalone id");

    // Explicit null layout is the same bucket as an omitted layout.
    app.post("/api/v1/drawings")
        .acting_as(&user)
        .json(json!({
            "instrument_id": instrument.id,
            "layout_id": null,
            "tool_type": "ray",
            "points": sample_points(),
            "style": { "color": "#38bdf8", "lineWidth": 2 }
        }))
        .await
        .assert_status(201)
        .assert_json_path("data.layout_id", serde_json::Value::Null);

    // Every supported tool type can be created against a layout.
    let mut layout_ids = Vec::new();
    for (index, tool_type) in ALLOWED_TOOL_TYPES.iter().enumerate() {
        let res = app
            .post("/api/v1/drawings")
            .acting_as(&user)
            .json(json!({
                "instrument_id": instrument.id,
                "layout_id": layout.id,
                "tool_type": tool_type,
                "points": sample_points(),
                "is_locked": index == 0
            }))
            .await;
        res.assert_status(201)
            .assert_json_path("data.layout_id", layout.id.to_string())
            .assert_json_path("data.tool_type", *tool_type);

        let body: serde_json::Value = serde_json::from_str(&res.text()).expect("json");
        layout_ids.push(body["data"]["id"].as_str().expect("id").to_owned());
    }

    // Reverse the timestamps so ordering by created_at is not just insertion order.
    let base = 1_700_100_000_i64;
    for (index, id) in layout_ids.iter().enumerate() {
        let id = Uuid::parse_str(id).expect("uuid");
        let created_at = base + ((layout_ids.len() - 1 - index) as i64 * 60);
        db::query!("UPDATE chart_drawings SET created_at = to_timestamp({created_at}) WHERE id = {id}")
            .update()
            .await?;
    }

    let layout_list = app
        .get(format!(
            "/api/v1/drawings?instrument_id={}&layout_id={}",
            instrument.id, layout.id
        ))
        .acting_as(&user)
        .await;
    layout_list.assert_status(200).assert_json_path("success", true);
    let layout_body: serde_json::Value = serde_json::from_str(&layout_list.text()).expect("json");
    let layout_drawings = layout_body["data"].as_array().expect("drawings");
    assert_eq!(layout_drawings.len(), ALLOWED_TOOL_TYPES.len());

    for (index, drawing) in layout_drawings.iter().enumerate() {
        let expected = ALLOWED_TOOL_TYPES[ALLOWED_TOOL_TYPES.len() - 1 - index];
        assert_eq!(drawing["tool_type"], json!(expected));
        assert_eq!(drawing["layout_id"], json!(layout.id));
        assert_eq!(drawing["style"], json!({}));
    }

    let timestamps: Vec<&str> = layout_drawings
        .iter()
        .map(|drawing| drawing["created_at"].as_str().expect("created_at"))
        .collect();
    assert!(
        timestamps.windows(2).all(|pair| pair[0] <= pair[1]),
        "drawings must be ordered by created_at ASC"
    );

    // The layout-less bucket is isolated from the layout bucket.
    let standalone_list = app
        .get(format!("/api/v1/drawings?instrument_id={}", instrument.id))
        .acting_as(&user)
        .await;
    let standalone_body: serde_json::Value = serde_json::from_str(&standalone_list.text()).expect("json");
    let standalone_drawings = standalone_body["data"].as_array().expect("drawings");
    assert_eq!(standalone_drawings.len(), 2);
    assert!(standalone_drawings.iter().all(|drawing| drawing["layout_id"].is_null()));
    assert!(
        standalone_drawings
            .iter()
            .any(|drawing| drawing["id"] == json!(standalone_id))
    );

    // An unrelated instrument has no drawings.
    app.get(format!("/api/v1/drawings?instrument_id={}", other_instrument.id))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data", json!([]));

    Ok(())
}

#[laravel::test]
async fn drawings_partial_update_preserves_untouched_fields(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let initial_points = sample_points();
    let initial_style = json!({ "color": "#38bdf8", "lineWidth": 2 });

    let create_res = app
        .post("/api/v1/drawings")
        .acting_as(&user)
        .json(json!({
            "instrument_id": instrument.id,
            "tool_type": "rectangle",
            "points": initial_points.clone(),
            "style": initial_style.clone()
        }))
        .await;
    create_res.assert_status(201);
    let create_body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let drawing_id = create_body["data"]["id"].as_str().expect("id").to_owned();

    let update_res = app
        .put(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&user)
        .json(json!({ "is_locked": true }))
        .await;
    update_res
        .assert_status(200)
        .assert_json_path("data.is_locked", true)
        .assert_json_path("data.is_visible", true)
        .assert_json_path("data.style", initial_style.clone())
        .assert_json_path("data.points", initial_points.clone());

    let update_res = app
        .put(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&user)
        .json(json!({ "is_visible": false }))
        .await;
    update_res
        .assert_status(200)
        .assert_json_path("data.is_locked", true)
        .assert_json_path("data.is_visible", false)
        .assert_json_path("data.points", initial_points.clone());

    let new_style = json!({ "color": "#ff0000" });
    let update_res = app
        .put(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&user)
        .json(json!({ "style": new_style.clone() }))
        .await;
    update_res
        .assert_status(200)
        .assert_json_path("data.style", new_style)
        .assert_json_path("data.is_locked", true)
        .assert_json_path("data.is_visible", false)
        .assert_json_path("data.points", initial_points.clone());

    let new_points = json!([{ "time": 1_700_007_200_i64, "price": 97000.5 }]);
    let update_res = app
        .put(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&user)
        .json(json!({ "points": new_points.clone() }))
        .await;
    update_res
        .assert_status(200)
        .assert_json_path("data.points", new_points)
        .assert_json_path("data.style", json!({ "color": "#ff0000" }))
        .assert_json_path("data.is_locked", true)
        .assert_json_path("data.is_visible", false);

    // Invalid partial updates stay invalid.
    app.put(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&user)
        .json(json!({ "points": [] }))
        .await
        .assert_status(422);
    app.put(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&user)
        .json(json!({ "style": "bad" }))
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn drawings_delete_single_removes_row(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;

    let create_res = app
        .post("/api/v1/drawings")
        .acting_as(&user)
        .json(json!({
            "instrument_id": instrument.id,
            "tool_type": "hline",
            "points": [{ "time": 1_700_000_000_i64, "price": 95000.0 }]
        }))
        .await;
    create_res.assert_status(201);
    let body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let drawing_id = body["data"]["id"].as_str().expect("id").to_owned();

    app.delete(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.deleted", true);

    let uuid = Uuid::parse_str(&drawing_id).expect("uuid");
    assert!(ChartDrawing::find(uuid).await?.is_none());
    app.delete(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&user)
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test]
async fn drawings_clear_scopes_by_user_instrument_and_layout(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let other_instrument = Instrument::factory().binance().create().await?;
    let layout = ChartLayout::factory()
        .recycle(&user)
        .recycle(&instrument)
        .create()
        .await?;

    let create = async |owner: &User, instrument_id: i32, layout_id: Option<Uuid>| {
        app.post("/api/v1/drawings")
            .acting_as(owner)
            .json(json!({
                "instrument_id": instrument_id,
                "layout_id": layout_id,
                "tool_type": "trendline",
                "points": sample_points()
            }))
            .await
    };

    let standalone = create(&user, instrument.id, None).await;
    standalone.assert_status(201);
    let standalone_body: serde_json::Value = serde_json::from_str(&standalone.text()).expect("json");
    let standalone_id = Uuid::parse_str(standalone_body["data"]["id"].as_str().expect("standalone id")).expect("uuid");

    let in_layout = create(&user, instrument.id, Some(layout.id)).await;
    in_layout.assert_status(201);
    let in_layout_body: serde_json::Value = serde_json::from_str(&in_layout.text()).expect("json");
    let in_layout_id = Uuid::parse_str(in_layout_body["data"]["id"].as_str().expect("layout id")).expect("uuid");

    let other_instrument_drawing = create(&user, other_instrument.id, None).await;
    other_instrument_drawing.assert_status(201);
    let other_instrument_body: serde_json::Value =
        serde_json::from_str(&other_instrument_drawing.text()).expect("json");
    let other_instrument_id = Uuid::parse_str(
        other_instrument_body["data"]["id"]
            .as_str()
            .expect("other instrument id"),
    )
    .expect("uuid");

    let foreign_owner = create(&other, instrument.id, None).await;
    foreign_owner.assert_status(201);
    let foreign_owner_body: serde_json::Value = serde_json::from_str(&foreign_owner.text()).expect("json");
    let foreign_owner_id =
        Uuid::parse_str(foreign_owner_body["data"]["id"].as_str().expect("foreign owner id")).expect("uuid");

    // Clearing the layout-less bucket removes only this user's instrument drawing.
    app.delete(format!("/api/v1/drawings?instrument_id={}", instrument.id))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.deleted_count", 1);

    assert!(ChartDrawing::find(standalone_id).await?.is_none());
    assert!(ChartDrawing::find(in_layout_id).await?.is_some());
    assert!(ChartDrawing::find(other_instrument_id).await?.is_some());
    assert!(ChartDrawing::find(foreign_owner_id).await?.is_some());

    // Clearing a layout removes only that layout's drawings.
    app.delete(format!(
        "/api/v1/drawings?instrument_id={}&layout_id={}",
        instrument.id, layout.id
    ))
    .acting_as(&user)
    .await
    .assert_status(200)
    .assert_json_path("data.deleted_count", 1);

    assert!(ChartDrawing::find(in_layout_id).await?.is_none());
    assert!(ChartDrawing::find(other_instrument_id).await?.is_some());
    assert!(ChartDrawing::find(foreign_owner_id).await?.is_some());

    // Clearing another instrument leaves the other user's drawing alone.
    app.delete(format!("/api/v1/drawings?instrument_id={}", other_instrument.id))
        .acting_as(&user)
        .await
        .assert_status(200)
        .assert_json_path("data.deleted_count", 1);

    assert!(ChartDrawing::find(other_instrument_id).await?.is_none());
    assert!(ChartDrawing::find(foreign_owner_id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn drawings_validation_rejects_invalid_payloads(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;

    let create = async |payload: serde_json::Value| app.post("/api/v1/drawings").acting_as(&user).json(payload).await;

    let invalid_tool = create(json!({
        "instrument_id": instrument.id,
        "tool_type": "curve",
        "points": sample_points()
    }))
    .await;
    invalid_tool.assert_status(422);

    let empty_points = create(json!({
        "instrument_id": instrument.id,
        "tool_type": "trendline",
        "points": []
    }))
    .await;
    empty_points.assert_status(422);

    let too_many_points: Vec<serde_json::Value> = (0..11)
        .map(|index| json!({ "time": 1_700_000_000_i64 + index, "price": 95000.0 }))
        .collect();
    let too_many = create(json!({
        "instrument_id": instrument.id,
        "tool_type": "trendline",
        "points": too_many_points
    }))
    .await;
    too_many.assert_status(422);

    let zero_time = create(json!({
        "instrument_id": instrument.id,
        "tool_type": "trendline",
        "points": [{ "time": 0, "price": 95000.0 }]
    }))
    .await;
    zero_time.assert_status(422);

    let negative_time = create(json!({
        "instrument_id": instrument.id,
        "tool_type": "trendline",
        "points": [{ "time": -60, "price": 95000.0 }]
    }))
    .await;
    negative_time.assert_status(422);

    let non_finite_price = create(json!({
        "instrument_id": instrument.id,
        "tool_type": "trendline",
        "points": [{ "time": 1_700_000_000_i64, "price": "NaN" }]
    }))
    .await;
    non_finite_price.assert_status(422);

    let bad_style = create(json!({
        "instrument_id": instrument.id,
        "tool_type": "trendline",
        "points": sample_points(),
        "style": "not-an-object"
    }))
    .await;
    bad_style.assert_status(422);

    let missing_instrument = create(json!({
        "instrument_id": 999_999,
        "tool_type": "trendline",
        "points": sample_points()
    }))
    .await;
    missing_instrument.assert_status(422);

    Ok(())
}

#[laravel::test]
async fn drawings_cross_user_isolation(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let instrument = Instrument::factory().binance().create().await?;
    let layout = ChartLayout::factory()
        .recycle(&owner)
        .recycle(&instrument)
        .create()
        .await?;

    let create_res = app
        .post("/api/v1/drawings")
        .acting_as(&owner)
        .json(json!({
            "instrument_id": instrument.id,
            "tool_type": "trendline",
            "points": sample_points()
        }))
        .await;
    create_res.assert_status(201);
    let body: serde_json::Value = serde_json::from_str(&create_res.text()).expect("json");
    let drawing_id = Uuid::parse_str(body["data"]["id"].as_str().expect("id")).expect("uuid");

    app.put(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&other)
        .json(json!({ "is_locked": true }))
        .await
        .assert_status(404);
    app.delete(format!("/api/v1/drawings/{drawing_id}"))
        .acting_as(&other)
        .await
        .assert_status(404);
    app.post("/api/v1/drawings")
        .acting_as(&other)
        .json(json!({
            "instrument_id": instrument.id,
            "layout_id": layout.id,
            "tool_type": "trendline",
            "points": sample_points()
        }))
        .await
        .assert_status(404);

    app.get(format!("/api/v1/drawings?instrument_id={}", instrument.id))
        .acting_as(&other)
        .await
        .assert_status(200)
        .assert_json_path("data", json!([]));

    app.delete(format!("/api/v1/drawings?instrument_id={}", instrument.id))
        .acting_as(&other)
        .await
        .assert_status(200)
        .assert_json_path("data.deleted_count", 0);

    assert!(ChartDrawing::find(drawing_id).await?.is_some());
    app.get(format!("/api/v1/drawings?instrument_id={}", instrument.id))
        .acting_as(&owner)
        .await
        .assert_status(200)
        .assert_json_path("data.0.id", drawing_id.to_string());

    Ok(())
}
