//! In-process echo pipeline — the M0 default.
//!
//! It exists so the whole HTTP/WS stack can be exercised end to end without a
//! model, a network call or the Python sidecar. Text is emitted in small chunks
//! so the `assistant_delta` framing is actually exercised by tests and by
//! manual `hc run` sessions.

use async_trait::async_trait;
use futures::stream;
use futures::StreamExt;

use crate::pipeline::{Chunk, ChunkStream, PipelineError, TurnPipeline, UserTurn};

const DEFAULT_CHUNK_CHARS: usize = 24;

#[derive(Debug, Clone)]
pub struct EchoProcessor {
    chunk_chars: usize,
}

impl Default for EchoProcessor {
    fn default() -> Self {
        EchoProcessor::new(DEFAULT_CHUNK_CHARS)
    }
}

impl EchoProcessor {
    pub fn new(chunk_chars: usize) -> Self {
        EchoProcessor {
            chunk_chars: chunk_chars.max(1),
        }
    }
}

#[async_trait]
impl TurnPipeline for EchoProcessor {
    fn name(&self) -> &'static str {
        "echo"
    }

    async fn start_turn(&self, turn: UserTurn) -> Result<ChunkStream, PipelineError> {
        let mut items: Vec<Result<Chunk, PipelineError>> = Vec::new();
        let mut buffer = String::new();
        for ch in turn.text.chars() {
            buffer.push(ch);
            if buffer.chars().count() >= self.chunk_chars {
                items.push(Ok(Chunk::Delta(std::mem::take(&mut buffer))));
            }
        }
        if !buffer.is_empty() {
            items.push(Ok(Chunk::Delta(buffer)));
        }
        items.push(Ok(Chunk::Done));
        Ok(stream::iter(items).boxed())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::collect_text;

    fn turn(text: &str) -> UserTurn {
        UserTurn {
            agent_id: "agent-1".to_string(),
            thread_id: Some("thread-1".to_string()),
            text: text.to_string(),
        }
    }

    #[tokio::test]
    async fn echo_round_trips_text() {
        let processor = EchoProcessor::new(4);
        let text = "你好，HappyClaw ✔";
        let collected = collect_text(&processor, turn(text)).await.expect("echo");
        assert_eq!(collected, text);
    }

    #[tokio::test]
    async fn echo_emits_multiple_chunks_for_long_text() {
        let processor = EchoProcessor::new(3);
        let stream = processor
            .start_turn(turn("abcdefghij"))
            .await
            .expect("start");
        let chunks: Vec<_> = futures::StreamExt::collect::<Vec<_>>(stream).await;
        // 10 chars / 3 = 3 deltas + 1 done
        assert_eq!(chunks.len(), 5);
        assert_eq!(chunks.last().unwrap().as_ref().unwrap(), &Chunk::Done);
    }
}
