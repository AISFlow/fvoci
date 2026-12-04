//! Serving a file as its record says: a `HEAD` answered from the record alone, and a
//! stored object whose length is not the record's refused rather than sent cut.

use fvoci_model::ContainerVisibility;
use reqwest::{Method, StatusCode};

use super::{
    board_with_attachment, key_of, local_file_op_count, save_raw_file_record, upload, uploaded_id,
};
use crate::common::{Client, Setup, TEST_WORKSPACE_ID, TEST_WS, TestServer};

/// A `HEAD` of a file, of a version of it or of a shared one answers the headers of the
/// whole file from its record and reads nothing of the storage: no `GET`, no `HEAD`,
/// whatever `Range` it carries.
#[tokio::test]
async fn a_head_of_a_file_is_answered_from_its_record_without_reading_it() {
    // Public links on, for the shared file.
    let ts = Setup::local_mode()
        .metrics_at("127.0.0.1:0")
        .start()
        .await
        .init_basic()
        .await;
    let (board, file_id) = board_with_attachment(&ts).await;
    let url = format!("{TEST_WS}/containers/{}/files/{file_id}", board.id);
    let read_token = ts.share(&board.id).await;
    let shared_url = format!(
        "/shared/{}/files/{file_id}?readToken={read_token}",
        board.id
    );
    let whole = ts.client.get(&url).await;
    whole.check_ok();
    let length = whole.body.len().to_string();
    let etag = whole.header("etag");
    let gets = local_file_op_count(&crate::metrics::scrape(&ts).await, "get");

    for (label, client, target, range) in [
        ("getFile", &ts.client, url.clone(), None),
        (
            "getFile with a range",
            &ts.client,
            url.clone(),
            Some("bytes=0-4"),
        ),
        (
            "getFileVersion",
            &ts.client,
            format!("{url}/versions/1"),
            None,
        ),
        ("getSharedFile", &ts.anonymous(), shared_url.clone(), None),
    ] {
        let mut request = client.request(Method::HEAD, &target);
        if let Some(range) = range {
            request = request.header("Range", range);
        }
        let head = Client::send(request).await;
        assert_eq!(head.status, StatusCode::OK, "{label}");
        assert_eq!(head.header("content-length"), length, "{label}: the whole");
        assert_eq!(head.header("etag"), etag, "{label}");
        assert_eq!(head.header("accept-ranges"), "bytes", "{label}");
        assert!(head.body.is_empty(), "{label}: no body");
    }
    Client::send(
        ts.client
            .request(Method::HEAD, &url)
            .header("If-None-Match", &etag),
    )
    .await
    .check_status(StatusCode::NOT_MODIFIED);

    let after = crate::metrics::scrape(&ts).await;
    assert_eq!(
        local_file_op_count(&after, "get"),
        gets,
        "HEAD reads nothing"
    );
    assert_eq!(
        local_file_op_count(&after, "head"),
        0.0,
        "nor asks its size"
    );
    ts.teardown().await;
}

/// A record whose size is not the length of its stored bytes is refused with a 500,
/// whole or in part and on every route that sends it, rather than sent cut short or past
/// its `Content-Length`; a `HEAD` reads no bytes and answers from the record.
#[tokio::test]
async fn a_file_unlike_its_record_is_refused_not_sent_cut() {
    let ts = Setup::local_mode().start().await.init_basic().await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    assert_mismatched_sizes_are_refused(&ts, &board.id).await;
    ts.teardown().await;
}

/// [`a_file_unlike_its_record_is_refused_not_sent_cut`] on the object store, which
/// answers `416` to a range past the object.
#[tokio::test]
async fn s3_a_file_unlike_its_record_is_refused_not_sent_cut() {
    let s3 = crate::fake_s3::FakeS3::start().await;
    // Public links on, for the shared file.
    let ts = Setup::local_mode()
        .s3(s3.config())
        .start()
        .await
        .init_basic()
        .await;
    let board = ts
        .create_board(TEST_WORKSPACE_ID, ContainerVisibility::Open)
        .await;
    assert_mismatched_sizes_are_refused(&ts, &board.id).await;

    // An object replaced behind the server's back, shorter than its record.
    let file_id = uploaded_id(&upload(&ts.client, &board.id, "notes.txt", b"0123456789").await);
    let record = ts
        .app
        .store()
        .get_file_record(&board.id, &file_id)
        .await
        .expect("the record");
    let url = format!("{TEST_WS}/containers/{}/files/{file_id}", board.id);
    ts.client.get(&url).await.check_ok();
    s3.put_object(&record.path, b"0123".to_vec());
    ts.client
        .get(&url)
        .await
        .check_status(StatusCode::INTERNAL_SERVER_ERROR);
    Client::send(
        ts.client
            .request(Method::GET, &url)
            .header("Range", "bytes=6-9"),
    )
    .await
    .check_status(StatusCode::INTERNAL_SERVER_ERROR);
    ts.teardown().await;
}

/// Plants files whose records say another size than their 10 stored bytes, and checks
/// what `getFile`, `getFileVersion` and `getSharedFile` answer.
async fn assert_mismatched_sizes_are_refused(ts: &TestServer, board_id: &str) {
    let read_token = ts.share(board_id).await;
    let anonymous = ts.anonymous();
    for (recorded, whole, ranged) in [
        (10, StatusCode::OK, StatusCode::PARTIAL_CONTENT),
        (
            20,
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
        (
            5,
            StatusCode::INTERNAL_SERVER_ERROR,
            StatusCode::INTERNAL_SERVER_ERROR,
        ),
    ] {
        let secret = fvoci_server::auth::secret::new_secret();
        let file_id = format!("{secret}.txt");
        let path = key_of(ts, board_id, &secret).await;
        ts.app
            .files()
            .write(&path, &mut &b"0123456789"[..])
            .await
            .expect("the object is written");
        save_raw_file_record(ts, board_id, &file_id, path, recorded, "plain.txt", ".txt").await;
        let url = format!("{TEST_WS}/containers/{board_id}/files/{file_id}");
        let routes = [
            ("getFile", &ts.client, url.clone()),
            ("getFileVersion", &ts.client, format!("{url}/versions/1")),
            (
                "getSharedFile",
                &anonymous,
                format!("/shared/{board_id}/files/{file_id}?readToken={read_token}"),
            ),
        ];

        for (route, client, target) in routes {
            let case = format!("{route}, a record of {recorded} bytes");
            let response = Client::send(client.request(Method::GET, &target)).await;
            assert_eq!(response.status, whole, "{case}: {}", response.text());
            response.check_status(whole);
            if whole == StatusCode::OK {
                assert_eq!(response.body, b"0123456789", "{case}: a record that agrees");
            }
            let part = Client::send(
                client
                    .request(Method::GET, &target)
                    .header("Range", "bytes=1-3"),
            )
            .await;
            assert_eq!(part.status, ranged, "{case}, a range: {}", part.text());
            part.check_status(ranged);
            let head = Client::send(client.request(Method::HEAD, &target)).await;
            assert_eq!(head.status, StatusCode::OK, "{case}, a HEAD");
            assert_eq!(
                head.header("content-length"),
                recorded.to_string(),
                "{case}: a HEAD answers from the record"
            );
        }
    }
}
