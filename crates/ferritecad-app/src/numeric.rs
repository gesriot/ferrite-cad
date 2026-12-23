// SPDX-License-Identifier: MIT

use crate::{App, AppEvent, Loads, creates::Creates, exports::Exports, sessions};
use ferritecad_document::{DocumentVersion, EditChange};

pub(crate) const EXPRESSION_REFUSAL: &str =
    "This value is an expression; edit its text in Parameters → Values.";

/// Window state checked by a form button and rechecked when it submits its request.
pub(crate) type FormGuard = fn(&Creates, &Loads, &Exports, &sessions::Sessions) -> bool;

/// Common admission check for the form guards. Each button uses its own form guard.
pub(crate) fn can_apply(
    creates: &crate::creates::Creates,
    loads: &crate::Loads,
    exports: &crate::exports::Exports,
    sessions: &sessions::Sessions,
) -> bool {
    !creates.making_new() && crate::document_io_idle(loads, exports) && sessions.takes_form_apply()
}

/// Keep solids and its handler wait for other editors to close.
pub(crate) fn can_keep_solids(
    creates: &Creates,
    loads: &Loads,
    exports: &Exports,
    sessions: &sessions::Sessions,
) -> bool {
    can_apply(creates, loads, exports, sessions)
        && (!creates.sketch.active() || creates.sketch.keep_solids.editing())
}

/// Shared by the saved Cut form's Apply button and its request handler.
pub(crate) fn can_apply_cut(
    creates: &Creates,
    loads: &Loads,
    exports: &Exports,
    sessions: &sessions::Sessions,
) -> bool {
    can_apply(creates, loads, exports, sessions) && creates.can_apply_cut()
}

/// Shared by the Cut creation form's Add button and its request handler.
pub(crate) fn can_add_cut(
    creates: &Creates,
    loads: &Loads,
    exports: &Exports,
    sessions: &sessions::Sessions,
) -> bool {
    can_apply(creates, loads, exports, sessions) && creates.can_add_cut()
}

/// Shared by the saved Fillet radius form's Apply button and its request handler.
pub(crate) fn can_apply_fillet_radius(
    creates: &Creates,
    loads: &Loads,
    exports: &Exports,
    sessions: &sessions::Sessions,
) -> bool {
    can_apply(creates, loads, exports, sessions) && creates.can_apply_fillet_radius()
}

/// Shared by the Fillet creation form's Add button and its request handler.
pub(crate) fn can_add_fillet(
    creates: &Creates,
    loads: &Loads,
    exports: &Exports,
    sessions: &sessions::Sessions,
) -> bool {
    can_apply(creates, loads, exports, sessions) && creates.can_add_fillet()
}

/// Shared by the saved Chamfer distance form's Apply button and its request handler.
pub(crate) fn can_apply_chamfer_distance(
    creates: &Creates,
    loads: &Loads,
    exports: &Exports,
    sessions: &sessions::Sessions,
) -> bool {
    can_apply(creates, loads, exports, sessions) && creates.can_apply_chamfer_distance()
}

/// Shared by the Chamfer creation form's Add button and its request handler.
pub(crate) fn can_add_chamfer(
    creates: &Creates,
    loads: &Loads,
    exports: &Exports,
    sessions: &sessions::Sessions,
) -> bool {
    can_apply(creates, loads, exports, sessions) && creates.can_add_chamfer()
}

impl App {
    pub(crate) fn apply_expressions(
        &mut self,
        allowed: FormGuard,
        expected: DocumentVersion,
        changes: Vec<EditChange>,
    ) {
        if !allowed(&self.creates, &self.loads, &self.exports, &self.sessions) {
            self.input.request_redraw();
            return;
        }
        let proxy = self.proxy.clone();
        self.sessions
            .apply(expected, changes, move |generation, result| {
                let _ = proxy.send_event(AppEvent::Applied {
                    generation,
                    result: Box::new(result),
                });
            });
        self.input.request_redraw();
    }

    pub(crate) fn apply_edge_and_piece_requests(&mut self) {
        if let Some(request) = self.creates.sketch.fillets.take_apply_request() {
            self.apply_expressions(can_apply_fillet_radius, request.expected, request.changes);
        }
        if let Some(request) = self.creates.sketch.fillets.take_add_request() {
            self.apply_expressions(can_add_fillet, request.expected, request.changes);
        }
        if let Some(request) = self.creates.sketch.chamfers.take_apply_request() {
            self.apply_expressions(
                can_apply_chamfer_distance,
                request.expected,
                request.changes,
            );
        }
        if let Some(request) = self.creates.sketch.chamfers.take_add_request() {
            self.apply_expressions(can_add_chamfer, request.expected, request.changes);
        }
        if let Some(request) = self.creates.sketch.keep_solids.take_request() {
            self.apply_expressions(can_keep_solids, request.expected, request.changes);
        }
    }
}

/// A length the way a drawing states one.
///
/// Millimetres, which is the only unit this document has, printed as the
/// number that was stored rather than rounded to a house style: a size a
/// person typed is a size they should be able to recognise.
pub(crate) fn mm(value: f64) -> String {
    value.to_string()
}
