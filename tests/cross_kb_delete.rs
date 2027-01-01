//! 进程内验证跨批次删除。运行 cargo test --locked --all-features --test cross_kb_delete -- --nocapture
mod common;

use common::*;

fn isolated_setup() {
    // common 会新建临时数据库与数据目录。拒绝将索引或文件清理指向目录外的路径配置。
    for (key, _) in std::env::vars_os() {
        let key = key.to_string_lossy();
        assert!(!(key.starts_with("HTKNOW_") && key.ends_with("_PATH")), "unset {key} before this test");
    }
    setup_env();
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Case {
    Normal,
    External,
    Internal,
    Subtree,
    Rollback,
    ConcurrentReference,
}

#[tokio::test]
async fn unreferenced_source_deletes_all_batches() {
    check_delete(Case::Normal).await;
}

#[tokio::test]
async fn shared_source_must_not_be_partially_deleted() {
    check_delete(Case::External).await;
}

#[tokio::test]
async fn same_kb_reuse_across_batches_deletes_together() {
    check_delete(Case::Internal).await;
}

#[tokio::test]
async fn child_kb_reuse_is_internal_to_subtree() {
    check_delete(Case::Subtree).await;
}

#[tokio::test]
async fn late_sql_error_rolls_back_files_slices_and_artifact() {
    check_delete(Case::Rollback).await;
}

#[tokio::test]
async fn concurrent_attachment_blocks_deletion_without_data_loss() {
    check_delete(Case::ConcurrentReference).await;
}

async fn check_delete(case: Case) {
    isolated_setup();
    let shared = matches!(case, Case::External | Case::ConcurrentReference);
    let app = app().await;
    let pool = get_pool().await;
    let owner = TestUser::with_role("batch-owner", "user");
    let kb = insert_kb(&pool, &owner, "source", "analysis", None, false).await;
    let dir = tempfile::tempdir_in(&setup_env().data_dir).unwrap();

    // 填满首批 500 条，再放入持有切片的源文件。复用关系沿用 search_rebuild 的测试数据结构。
    let mut first = 0;
    for i in 0..500 {
        let name = format!("seed-{i}.txt");
        let path = dir.path().join(&name);
        std::fs::write(&path, i.to_string()).unwrap();
        let id = insert_file(&pool, &owner, &name, &path, Some(kb), vec![], false).await;
        if i == 0 {
            first = id;
        }
    }
    std::fs::write(dir.path().join("source.txt"), "shared content").unwrap();
    let source =
        insert_file(&pool, &owner, "source.txt", &dir.path().join("source.txt"), Some(kb), vec![], false).await;
    insert_slice(&pool, source, "shared content").await;
    let artifact = sqlx::query(
        "INSERT INTO parse_artifacts (artifact_key, content_hash, slice_type, parser_version, config_hash, source_file_id) \
         VALUES (?, 'shared', 'text', 'builtin-v1', 'test', ?)",
    )
    .bind(format!("artifact-{source}"))
    .bind(source)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let (reader_kb, reader) = if shared || case == Case::Subtree {
        let parent = (case == Case::Subtree).then_some(kb);
        let other = insert_kb(&pool, &owner, "reference", "analysis", parent, false).await;
        let path = dir.path().join("copy.txt");
        std::fs::write(&path, "shared content").unwrap();
        (other, insert_file(&pool, &owner, "copy.txt", &path, Some(other), vec![], false).await)
    } else if case == Case::Internal {
        (kb, first)
    } else {
        (kb, source)
    };
    let link = "UPDATE files SET hash = 'shared', status = 1, artifact_id = ? WHERE id = ?";
    sqlx::query(link).bind(artifact).bind(source).execute(&pool).await.unwrap();
    let mut writer = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
    sqlx::query(link).bind(artifact).bind(reader).execute(&mut *writer).await.unwrap();

    let pending = if case == Case::ConcurrentReference {
        Some(writer)
    } else {
        writer.commit().await.unwrap();
        None
    };
    let check_reader = || async {
        if shared {
            let url = format!("/api/v1/knowledge/knowledge_base/{reader_kb}/files");
            let res = app.clone().oneshot(authed_empty_request("GET", url, &owner)).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            let page = response_json(res).await;
            assert_eq!(page["total"], 1);
            assert_eq!(page["items"][0]["id"], reader);
        }
        let req = authed_empty_request("GET", format!("/api/v1/knowledge/files/{reader}/slices"), &owner);
        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let slices = response_json(res).await;
        assert_eq!(slices.as_array().unwrap().len(), 1);
        assert_eq!(slices[0]["file_id"], reader);
        assert_eq!(slices[0]["content"], "shared content");
    };
    let rows = || {
        sqlx::query_as::<_, (i64, i64, Option<i64>)>(
            "SELECT id, status, artifact_id FROM files WHERE kb_id = ? ORDER BY id",
        )
        .bind(kb)
        .fetch_all(&pool)
    };
    let before = rows().await.unwrap();
    assert_eq!(before.len(), 501);
    if pending.is_none() {
        check_reader().await;
    }
    if case == Case::Rollback {
        // 只有已执行文件删除、即将删除库时才触发，验证先前全部 SQL 和磁盘清理的边界。
        sqlx::query(&format!(
            "CREATE TRIGGER fail_kb_{kb} BEFORE DELETE ON knowledge_bases WHEN OLD.id = {kb}
             BEGIN SELECT RAISE(ABORT, 'forced final delete failure'); END"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    let url = format!("/api/v1/knowledge/knowledge_base/{kb}");
    let delete = app.clone().oneshot(authed_empty_request("DELETE", &url, &owner));
    tokio::pin!(delete);
    if let Some(tx) = pending {
        // 写者已修改复用关系但尚未提交。先启动删除，确认其等待该写者后再提交。
        assert!(futures::poll!(&mut delete).is_pending());
        tx.commit().await.unwrap();
    }
    let res = delete.await.unwrap();
    let status = res.status();
    let after = rows().await.unwrap();
    let detail = app.clone().oneshot(authed_empty_request("GET", url, &owner)).await.unwrap().status();
    let has_artifact: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM parse_artifacts WHERE id = ?)")
        .bind(artifact)
        .fetch_one(&pool)
        .await
        .unwrap();
    println!("{case:?}, DELETE {status}, source GET {detail}, files 501 -> {}", after.len());
    if shared || case == Case::Rollback {
        check_reader().await;
        assert_eq!(before, after);
        assert_eq!(detail, StatusCode::OK);
        assert!(has_artifact);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), if shared { 502 } else { 501 });
        if shared {
            assert_eq!(status, StatusCode::CONFLICT);
            assert_eq!(response_json(res).await["code"], 409);
        } else {
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        }
    } else {
        assert_eq!(status, StatusCode::OK);
        assert_eq!(detail, StatusCode::NOT_FOUND);
        assert!(after.is_empty());
        assert!(!has_artifact);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        let slices = format!("/api/v1/knowledge/files/{reader}/slices");
        assert_eq!(
            app.oneshot(authed_empty_request("GET", slices, &owner)).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn batch_delete_distinguishes_external_and_internal_reuse() -> anyhow::Result<()> {
    isolated_setup();
    let app = app().await;
    let pool = get_pool().await;
    let owner = TestUser::with_role("batch-file-owner", "user");
    let dir = tempfile::tempdir_in(&setup_env().data_dir)?;
    let mut files = Vec::new();
    for name in ["source", "first", "second"] {
        let kb = insert_kb(&pool, &owner, name, "analysis", None, false).await;
        let path = dir.path().join(name);
        std::fs::write(&path, "one shared slice")?;
        files.push(insert_file(&pool, &owner, name, &path, Some(kb), vec![], false).await);
    }
    let source = files[0];
    insert_slice(&pool, source, "one shared slice").await;
    let artifact = sqlx::query(
        "INSERT INTO parse_artifacts (artifact_key, content_hash, slice_type, parser_version, config_hash, source_file_id)
         VALUES (?, 'batch', 'text', 'builtin-v1', 'test', ?)",
    ).bind(format!("batch-{source}")).bind(source).execute(&pool).await?.last_insert_rowid();
    for id in &files {
        sqlx::query("UPDATE files SET status = 1, artifact_id = ? WHERE id = ?")
            .bind(artifact)
            .bind(id)
            .execute(&pool)
            .await?;
    }

    let batch = || {
        authed_json_request(
            "POST",
            "/api/v1/knowledge/files/batch-delete",
            &owner,
            serde_json::json!({"ids": &files[..2], "strict": true}),
        )
    };
    let single = |id| authed_empty_request("DELETE", format!("/api/v1/knowledge/files/{id}"), &owner);
    for request in [single(source), batch()] {
        assert_eq!(app.clone().oneshot(request).await?.status(), StatusCode::CONFLICT);
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 3);
        for id in &files {
            let url = format!("/api/v1/knowledge/files/{id}/slices");
            let res = app.clone().oneshot(authed_empty_request("GET", url, &owner)).await?;
            assert_eq!(res.status(), StatusCode::OK);
            assert_eq!(response_json(res).await[0]["content"], "one shared slice");
        }
    }
    assert_eq!(app.clone().oneshot(single(files[2])).await?.status(), StatusCode::OK);
    let res = app.oneshot(batch()).await?;
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(response_json(res).await["deleted"], 2);
    assert_eq!(std::fs::read_dir(dir.path())?.count(), 0);
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM parse_artifacts WHERE id = ?").bind(artifact).fetch_one(&pool).await?;
    assert_eq!(count, 0);
    Ok(())
}
