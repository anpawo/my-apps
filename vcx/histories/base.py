from abc import ABC, abstractmethod


class History(ABC):
    """What the archive asks of one provider; a module that leaves a piece out cannot be imported."""

    @property
    @abstractmethod
    def name(self):
        """The provider as records name it."""

    @abstractmethod
    def files(self, home, native_id, hint):
        """The transcripts of a conversation and every file it owns, them included; None when VCX's record is the whole history.
        `hint` is the transcript path the record holds, or None."""

    @abstractmethod
    def identity_check(self, native_id):
        """A check run on each open file before it is captured, raising when the file belongs to another conversation, or None."""
