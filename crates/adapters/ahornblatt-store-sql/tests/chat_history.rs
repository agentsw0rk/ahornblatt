//! Conversations in SQL (F07.3, ADR-0048), tested against SQLite.

use ahornblatt_agents::memory::ChatHistoryStore;
use ahornblatt_prompt::Message;
use ahornblatt_store_sql::SqlChatHistoryStore;

/// A fresh test directory and the URL of an SQLite file in it.
fn database(name: &str) -> (ahornblatt_test::TestDir, String) {
    let dir = ahornblatt_test::TestDir::new(name);
    let url = format!("sqlite://{}", dir.join("store.db").display());
    (dir, url)
}

#[tokio::test]
async fn saves_replaces_and_loads_conversations_across_connections() {
    let (_dir, url) = database("roundtrip");
    let store = SqlChatHistoryStore::connect(&url).await.unwrap();
    let first = [
        Message::user("My name is Arek."),
        Message::assistant("Noted."),
    ];

    store.save("arek", &first).await.unwrap();
    let mut longer = first.to_vec();
    longer.push(Message::user("What is my name?"));
    store.save("arek", &longer).await.unwrap();
    store
        .save("other", &[Message::user("Hello")])
        .await
        .unwrap();
    drop(store);
    let reopened = SqlChatHistoryStore::connect(&url).await.unwrap();

    assert_eq!(reopened.load("arek").await.unwrap(), longer);
    assert_eq!(
        reopened.load("other").await.unwrap(),
        [Message::user("Hello")]
    );
    assert_eq!(
        reopened.load("unknown").await.unwrap(),
        Vec::<Message>::new()
    );
}
