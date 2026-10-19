//! 10 §Wave C / Gate 1 / Gate 2: real-process contract replay, intentionally opt-in.
#[tokio::test]
#[ignore = "builds and boots lingarr-server; replays all fixtures (minutes)"]
async fn replay_recorded_contract() -> anyhow::Result<()> {
    lingarr_contract::replay::run().await
}
