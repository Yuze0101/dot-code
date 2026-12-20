use crate::error::HostError;
use crate::session_store::{now_string, StoredEvent};
use dot_code_core::cancel::CancelToken;
use dot_code_core::event::{
    ApprovalOutcome, ApprovalRequest, ApprovalResolution, Event, QuestionOutcome, QuestionRequest,
    QuestionResponse,
};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

#[derive(Clone)]
enum PendingRequest {
    Approval(ApprovalRequest),
    Question(QuestionRequest),
}

#[derive(Clone)]
enum PendingDecision {
    Approval(ApprovalResolution),
    Question(QuestionResponse),
}

#[derive(Clone)]
struct Pending {
    session_id: String,
    request: PendingRequest,
    decision: Option<PendingDecision>,
    complete: Option<StoredEvent>,
    resolver_waiting: bool,
}

#[derive(Default)]
struct Inner {
    pending: HashMap<String, Pending>,
}

#[derive(Clone, Default)]
pub(crate) struct InteractionBroker {
    inner: Arc<(Mutex<Inner>, Condvar)>,
}

impl std::fmt::Debug for InteractionBroker {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("InteractionBroker").finish()
    }
}

impl InteractionBroker {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn register_approval(
        &self,
        session_id: &str,
        request: ApprovalRequest,
    ) -> Result<(), String> {
        request.validate()?;
        let mut inner = self.lock();
        if inner.pending.contains_key(&request.id) {
            return Err(format!("duplicate approval request: {}", request.id));
        }
        let id = request.id.clone();
        inner.pending.insert(
            id,
            Pending {
                session_id: session_id.to_string(),
                request: PendingRequest::Approval(request),
                decision: None,
                complete: None,
                resolver_waiting: false,
            },
        );
        Ok(())
    }

    pub(crate) fn register_question(
        &self,
        session_id: &str,
        request: QuestionRequest,
    ) -> Result<(), String> {
        request.validate()?;
        let mut inner = self.lock();
        if inner.pending.contains_key(&request.id) {
            return Err(format!("duplicate question request: {}", request.id));
        }
        let id = request.id.clone();
        inner.pending.insert(
            id,
            Pending {
                session_id: session_id.to_string(),
                request: PendingRequest::Question(request),
                decision: None,
                complete: None,
                resolver_waiting: false,
            },
        );
        Ok(())
    }

    pub(crate) fn wait_approval(
        &self,
        request_id: &str,
        cancel: &CancelToken,
    ) -> ApprovalResolution {
        let mut inner = self.lock();
        loop {
            let Some(pending) = inner.pending.get_mut(request_id) else {
                return ApprovalResolution {
                    request_id: request_id.to_string(),
                    outcome: ApprovalOutcome::Cancelled,
                    option_id: None,
                    note: Some("Approval request is no longer pending.".to_string()),
                };
            };
            if let Some(PendingDecision::Approval(resolution)) = pending.decision.take() {
                return resolution;
            }
            if cancel.is_cancelled() {
                let resolution = ApprovalResolution {
                    request_id: request_id.to_string(),
                    outcome: ApprovalOutcome::Cancelled,
                    option_id: None,
                    note: None,
                };
                pending.decision = Some(PendingDecision::Approval(resolution.clone()));
                return resolution;
            }
            let (next, _) = self
                .inner
                .1
                .wait_timeout(inner, Duration::from_millis(40))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner = next;
        }
    }

    pub(crate) fn finish_approval(&self, session_id: &str, resolution: ApprovalResolution) {
        let event = Event::ApprovalResolved {
            session_id: session_id.to_string(),
            resolution: resolution.clone(),
        };
        self.finish(&resolution.request_id, event);
    }

    pub(crate) fn wait_question(&self, request_id: &str, cancel: &CancelToken) -> QuestionResponse {
        let mut inner = self.lock();
        loop {
            let Some(pending) = inner.pending.get_mut(request_id) else {
                return QuestionResponse {
                    request_id: request_id.to_string(),
                    outcome: QuestionOutcome::Cancelled,
                    answers: Vec::new(),
                };
            };
            if let Some(PendingDecision::Question(response)) = pending.decision.take() {
                return response;
            }
            if cancel.is_cancelled() {
                let response = QuestionResponse {
                    request_id: request_id.to_string(),
                    outcome: QuestionOutcome::Cancelled,
                    answers: Vec::new(),
                };
                pending.decision = Some(PendingDecision::Question(response.clone()));
                return response;
            }
            let (next, _) = self
                .inner
                .1
                .wait_timeout(inner, Duration::from_millis(40))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner = next;
        }
    }

    pub(crate) fn finish_question(&self, session_id: &str, response: QuestionResponse) {
        let event = Event::QuestionResolved {
            session_id: session_id.to_string(),
            response: response.clone(),
        };
        self.finish(&response.request_id, event);
    }

    fn finish(&self, request_id: &str, event: Event) {
        let mut inner = self.lock();
        let Some(pending) = inner.pending.get_mut(request_id) else {
            return;
        };
        pending.complete = Some(StoredEvent {
            seq: 0,
            timestamp: now_string(),
            event,
        });
        let waiting = pending.resolver_waiting;
        if !waiting {
            inner.pending.remove(request_id);
        }
        self.inner.1.notify_all();
    }

    pub(crate) fn resolve_approval(
        &self,
        session_id: &str,
        resolution: &ApprovalResolution,
    ) -> Result<Option<StoredEvent>, HostError> {
        let request_id = resolution.request_id.as_str();
        let mut inner = self.lock();
        let Some(pending) = inner.pending.get(request_id) else {
            return Ok(None);
        };
        if pending.session_id != session_id {
            return Err(HostError::message(
                "approval request belongs to another session",
            ));
        }
        let PendingRequest::Approval(request) = &pending.request else {
            return Err(HostError::message("request is not an approval"));
        };
        if pending.decision.is_some() || pending.resolver_waiting {
            return Err(HostError::message(format!(
                "approval request {request_id} is already resolved"
            )));
        }
        request
            .validate_resolution(resolution)
            .map_err(HostError::message)?;
        let pending = inner.pending.get_mut(request_id).expect("pending exists");
        pending.decision = Some(PendingDecision::Approval(resolution.clone()));
        pending.resolver_waiting = true;
        self.inner.1.notify_all();
        drop(inner);
        self.wait_for_complete(request_id)
    }

    pub(crate) fn resolve_question(
        &self,
        session_id: &str,
        response: &QuestionResponse,
    ) -> Result<Option<StoredEvent>, HostError> {
        let request_id = response.request_id.as_str();
        let mut inner = self.lock();
        let Some(pending) = inner.pending.get(request_id) else {
            return Ok(None);
        };
        if pending.session_id != session_id {
            return Err(HostError::message(
                "question request belongs to another session",
            ));
        }
        let PendingRequest::Question(request) = &pending.request else {
            return Err(HostError::message("request is not a question"));
        };
        if pending.decision.is_some() || pending.resolver_waiting {
            return Err(HostError::message(format!(
                "question request {request_id} is already resolved"
            )));
        }
        request
            .validate_response(response)
            .map_err(HostError::message)?;
        let pending = inner.pending.get_mut(request_id).expect("pending exists");
        pending.decision = Some(PendingDecision::Question(response.clone()));
        pending.resolver_waiting = true;
        self.inner.1.notify_all();
        drop(inner);
        self.wait_for_complete(request_id)
    }

    fn wait_for_complete(&self, request_id: &str) -> Result<Option<StoredEvent>, HostError> {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        let mut inner = self.lock();
        loop {
            let Some(pending) = inner.pending.get_mut(request_id) else {
                return Ok(None);
            };
            if let Some(complete) = pending.complete.take() {
                inner.pending.remove(request_id);
                self.inner.1.notify_all();
                return Ok(Some(complete));
            }
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                if let Some(pending) = inner.pending.get_mut(request_id) {
                    pending.resolver_waiting = false;
                }
                return Err(HostError::message(
                    "the active run did not finish recording the decision",
                ));
            }
            let (next, _) = self
                .inner
                .1
                .wait_timeout(inner, remaining.min(Duration::from_millis(100)))
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            inner = next;
        }
    }
}
