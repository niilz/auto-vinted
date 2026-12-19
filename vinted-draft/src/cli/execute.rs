use super::*;
use args::Action as ExecAction;
pub(super) fn run(connection: args::Connection, action: ExecAction) -> Result<(), Error> {
    let url = connection.url;
    let timeout = Duration::from_secs(connection.timeout_secs);
    let client = BridgeClient::new(url, SessionToken::load()?)?;
    if let ExecAction::AutoCategory { photo, root } = action {
        let jev_client = build_jev_client()?;
        let mut live = LiveWorkflowBridge::new(&client, timeout);
        let mut live_bridge = BridgeAdapter(&mut live);
        let mut chooser = JevCategoryChooser::new(&jev_client, &photo)?;
        let report = select_category_tree(
            &mut live_bridge,
            &mut chooser,
            &CategoryTreeConfig {
                root_category: root,
                ..CategoryTreeConfig::default()
            },
        )?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if let ExecAction::AutoMaterials {
        photos,
        max_selections,
        crop_out,
    } = action
    {
        let jev_client = build_jev_client()?;
        let mut live = LiveWorkflowBridge::new(&client, timeout);
        let mut live_bridge = BridgeAdapter(&mut live);
        let config = MaterialOptionsConfig {
            max_selections,
            crop_out,
        };
        let report = apply_materials_to_bridge(&mut live_bridge, |options| {
            analyze_materials(&jev_client, &photos, options, &config)
        })?;
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if let ExecAction::AutoAttributes {
        photo,
        brand,
        size,
        condition,
    } = action
    {
        let request = AttributeRequest {
            brand,
            size,
            condition,
        };
        let mut live = LiveWorkflowBridge::new(&client, timeout);
        let mut live_bridge = BridgeAdapter(&mut live);
        let report = if let Some(photo_path) = photo {
            let jev_client = build_jev_client()?;
            let mut color_chooser = JevColorChooser::new(&jev_client, &photo_path)?;
            let mut cond_chooser = color_chooser.clone();
            apply_attributes_to_bridge(
                &mut live_bridge,
                Some(&mut color_chooser),
                Some(&mut cond_chooser),
                &request,
            )?
        } else {
            apply_attributes_to_bridge(&mut live_bridge, None, None, &request)?
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if let ExecAction::AutoLabels {
        photos,
        brand_candidates: extra_brands,
        brand_crop_out,
        size_crop_out,
    } = action
    {
        let config = LabelDetectConfig {
            brand_crop_out,
            size_crop_out,
        };
        return run_auto_labels(&client, timeout, &photos, &extra_brands, &config);
    }
    if let ExecAction::AutoMeasurements {
        inspect_only,
        report: report_path,
        set,
    } = action
    {
        let overrides = set.into_iter().map(|m| (m.0, m.1)).collect();
        return run_auto_measurements(
            &client,
            timeout,
            inspect_only,
            report_path.as_deref(),
            &overrides,
        );
    }
    if let ExecAction::PackageSize { label: wanted } = action {
        let mut live = LiveWorkflowBridge::new(&client, timeout);
        let chosen = select_package_size_on_bridge(&mut live, &wanted)?;
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "package_size": chosen }))?
        );
        return Ok(());
    }
    let outcome = match action {
        ExecAction::AutoCategory { .. }
        | ExecAction::AutoMaterials { .. }
        | ExecAction::AutoAttributes { .. }
        | ExecAction::AutoLabels { .. }
        | ExecAction::AutoMeasurements { .. }
        | ExecAction::PackageSize { .. } => unreachable!(),
        ExecAction::Inspect { note } => client.exec(
            &BrowserCommand::InspectDom {
                note: note.unwrap_or_default(),
            },
            timeout,
        )?,
        ExecAction::Fill => client.exec(&BrowserCommand::FillPlan, timeout)?,
        ExecAction::Click { target, exact } => {
            client.exec(&BrowserCommand::Click { target, exact }, timeout)?
        }
        ExecAction::Text { target, value } => {
            client.exec(&BrowserCommand::SetText { target, value }, timeout)?
        }
        ExecAction::Key { key } => client.exec(&BrowserCommand::PressKey { key }, timeout)?,
        ExecAction::Photo { path } => client.attach_photo_file(&path, timeout)?,
        ExecAction::Category { label } => {
            let inspect = |note: &str| -> Result<_, Error> {
                let result =
                    client.exec(&BrowserCommand::InspectDom { note: note.into() }, timeout)?;
                if !result.ok {
                    return Err(result.detail.into());
                }
                result.snapshot.ok_or_else(|| "DOM-Snapshot fehlt".into())
            };
            let before = inspect("before-category")?;
            let id = vinted_draft::category::category_target(&before, &label)?;
            let mut action = client.exec(
                &BrowserCommand::Click {
                    target: id.into(),
                    exact: true,
                },
                timeout,
            )?;
            if !action.ok {
                return Err(action.detail.into());
            }
            // Inspect again, rather than trusting a click on a text node or a stale menu.
            let after = inspect("after-category")?;
            vinted_draft::category::verify_category_step(&before, &after, &label)?;
            action.snapshot = Some(after);
            action
        }
    };
    let mut response = serde_json::to_value(&outcome)?;
    if let Some(dom) = &outcome.snapshot {
        response["open_fields"] =
            serde_json::to_value(vinted_draft::workflow::discover_fields(dom))?;
    }
    println!("{}", serde_json::to_string_pretty(&response)?);
    if outcome.ok {
        Ok(())
    } else {
        Err(format!("Browser-Aktion fehlgeschlagen: {}", outcome.detail).into())
    }
}

fn collect_live_labels(
    bridge: &mut impl AttributeBridge,
    trigger: &str,
    extract: fn(&DomSnapshot) -> Vec<vinted_draft::attributes::DomOption>,
) -> Result<Vec<String>, Error> {
    let _ = bridge.click_id(trigger)?;
    let open = bridge.inspect("auto-labels-read")?;
    let labels = extract(&open).into_iter().map(|o| o.label).collect();
    if !open.overlays.is_empty() {
        let _ = bridge.press_key("Escape")?;
        let _ = bridge.inspect("auto-labels-close")?;
    }
    Ok(labels)
}

fn run_auto_labels(
    client: &BridgeClient,
    timeout: Duration,
    photos: &[PathBuf],
    extra_brands: &[String],
    config: &LabelDetectConfig,
) -> Result<(), Error> {
    let jev_client = build_jev_client()?;
    let mut live = LiveWorkflowBridge::new(client, timeout);
    let mut bridge = BridgeAdapter(&mut live);

    let size_options = collect_live_labels(&mut bridge, SIZE_TRIGGER_TESTID, extract_size_options)?;
    let mut brand_candidates =
        collect_live_labels(&mut bridge, BRAND_TRIGGER_TESTID, extract_brand_options)?;
    for extra in extra_brands {
        if !brand_candidates
            .iter()
            .any(|b| b.eq_ignore_ascii_case(extra))
        {
            brand_candidates.push(extra.clone());
        }
    }

    let detection = analyze_brand_and_size(
        &jev_client,
        photos,
        &brand_candidates,
        &size_options,
        config,
    )?;
    let req = AttributeRequest {
        brand: detection.brand.as_ref().map(|b| b.label.clone()),
        size: detection.size.as_ref().map(|s| s.label.clone()),
        condition: None,
    };
    let applied = if req.brand.is_some() || req.size.is_some() {
        Some(apply_attributes_to_bridge(&mut bridge, None, None, &req)?)
    } else {
        None
    };

    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({
            "detection": detection,
            "applied": applied,
        }))?
    );
    Ok(())
}

fn run_auto_measurements(
    client: &BridgeClient,
    timeout: Duration,
    inspect_only: bool,
    report_path: Option<&Path>,
    overrides: &BTreeMap<String, f64>,
) -> Result<(), Error> {
    let mut live = LiveWorkflowBridge::new(client, timeout);
    let mut bridge = BridgeAdapter(&mut live);
    if inspect_only {
        let dom = bridge.inspect("auto-measurements-inspect")?;
        let fields = extract_measurement_fields(&dom);
        println!("{}", serde_json::to_string_pretty(&fields)?);
        return Ok(());
    }
    let mut values = if let Some(path) = report_path {
        let report: MeasurementReport = serde_json::from_str(&fs::read_to_string(path)?)?;
        values_from_measure_report(&report)
    } else {
        BTreeMap::new()
    };
    for (k, &v) in overrides {
        values.insert(k.clone(), v);
    }
    let applied = apply_measurements_to_bridge(&mut bridge, &values)?;
    println!("{}", serde_json::to_string_pretty(&applied)?);
    Ok(())
}
