// SPDX-License-Identifier: MIT
//! The work an interface asks for, done the same way whoever asked.
//!
//! A command line and a window are two ways of asking for one thing: take this
//! stored document, write it out as a file another program opens, and put that
//! file where it was asked for or nowhere at all. Everything about *how* that
//! is done — which scene is built, which writer is handed it, what makes the
//! last step atomic — is the same in both cases and lives here.
//!
//! Making a document is the same shape of question and is here for the same
//! reason: what a new document contains, and when a file appears at the path
//! the user chose, must not be two answers. See [`create_document`].
//!
//! # Why this crate exists at all
//!
//! It exists so that there is one of it. The command line had the whole route
//! inside its binary, which is a fine place for it right up until a second
//! interface needs the same route: a window cannot depend on a binary crate,
//! and the two ways out of that — copying the module, or starting the command
//! as a child process — are both ways of ending up with two exports that agree
//! until the day they do not.
//!
//! # What is deliberately not here
//!
//! No kernel implementation. The caller opens the session and hands it in, so
//! the thread that owns an Open CASCADE session is the thread that made it and
//! the one that ends it.
//!
//! No exit codes and no sentences for a person. A finished export is described
//! in terms of what it wrote and what it could not; whether that is a success,
//! a partial success or a number a script reads is a question about the
//! interface, and each of them answers it for itself.
//!
//! No window, no renderer, no picture. What is drawn on screen is never what
//! is written: an export is a cold read of the stored document, so the file is
//! a function of what was saved rather than of what a viewer happens to hold.

pub mod assembly;
pub use assembly::{prepare_external_part, update_external_part};
pub mod basic_shapes;
mod checkpoint;
pub mod drawing;
pub use checkpoint::{
    CheckpointCopy, CheckpointListing, CreateCheckpointRequest, DeleteCheckpointRequest,
    ExtractCheckpointRequest, create_checkpoint_copy, delete_checkpoint_copy, extract_checkpoint,
    list_checkpoints,
};
mod create;
mod polygon;
pub use polygon::{
    AnnularExtrusion, CircleExtrusion, FullTurnRevolution, PolygonExtrusion, RevolveAngle,
};
mod edit;
mod fbx;
mod import;
pub mod outline;
mod parts;
pub mod sizes;
pub use parts::{PartEdits, PartRefusal, add_step, make_step_bodies, part_body};
mod replacement;
pub use replacement::replace_step;
mod live;
mod publish;
mod recovery;
mod save;
mod session;
mod temp_registry;
pub use live::{LiveDocument, LiveEvaluator, PendingRevision};
mod dxf;
pub use dxf::{DXF_EXPORT_SOURCE_IS_DESTINATION, DxfExport, DxfSource, export_document_as_dxf};
mod step;
mod stl;
pub mod three_mf;
pub use step::{
    STEP_EXPORT_SOURCE_IS_DESTINATION, StepExport, StepOmission, export_document_as_step,
};
mod validate;

pub use recovery::{
    Ending, ExtractedRecovery, MAX_RECORDS, Publication, RECOVERY_DIR_ENV, RecordId, RecoveryClaim,
    RecoveryEntry, RecoveryHooks, RecoveryListing, RecoveryRecord, RecoveryRecorder,
    RecoveryRefusal, RecoveryStatus, RecoveryStore, RecoverySummary, RefusalKind, STALE_RECOVERY,
    default_recovery_root, format_utc, per_user_state_folder,
};
pub use save::{
    Conflict, SaveFailure, SaveFailureKind, SaveHooks, SaveKind, SavePlan, SaveTarget, Saved,
};
pub use session::{
    DocumentSession, HistoryLimits, Move, ProducedStep, STALE_STEP, Snapshot, StepCommit,
    StepTicket, UNTITLED, is_inside, names_same_file,
};
pub use validate::{ValidatedDocument, validate_document};

pub use create::{
    CreateDocumentRequest, CreatedAnnulus, CreatedDocument, NewDocument, PlateSize,
    create_document, create_document_in_kernel, create_document_with_kernel,
};
pub use edit::{EditRequest, EditedDocument, edit_copy, read_extrude_source};
pub use fbx::{FbxExport, FbxExportRequest, SOURCE_IS_DESTINATION, export_document_as_fbx};
pub use import::{
    ImportStepRequest, PublishedStepImport, STEP_SOURCE_IS_DESTINATION, StepImportOutcome,
    StepReadFacts, import_step_document, import_step_parts,
};
pub use publish::{
    Existing, Temporary, is_same_entry, path_entry_exists, refuse_source_as_destination,
};
pub use temp_registry::remove_owned_temporary_dirs;

pub use stl::{
    BodySelection, STL_SOURCE_IS_DESTINATION, StlBody, StlExport, StlExportRequest,
    export_document_as_stl, export_selected_stl, stl_bodies,
};
