//! Mutation names shared by the controller, companion transport, and saved journal.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mutation {
    Send,
    UploadImage,
    Stop,
    Answer,
    Launch,
    SelectModel,
    LaunchProject,
    ThreadAction,
}

impl Mutation {
    const ALL: [Self; 8] = [
        Self::Send,
        Self::UploadImage,
        Self::Stop,
        Self::Answer,
        Self::Launch,
        Self::SelectModel,
        Self::LaunchProject,
        Self::ThreadAction,
    ];

    pub(crate) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|op| op.name() == name)
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Send => "send",
            Self::UploadImage => "upload-image",
            Self::Stop => "stop",
            Self::Answer => "answer",
            Self::Launch => "launch",
            Self::SelectModel => "select-model",
            Self::LaunchProject => "launch-project",
            Self::ThreadAction => "thread-action",
        }
    }

    pub(crate) fn is_launch(self) -> bool {
        matches!(self, Self::Launch | Self::LaunchProject)
    }
}

impl fmt::Display for Mutation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
