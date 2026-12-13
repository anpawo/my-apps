from abc import ABC, abstractmethod


def piece(description):
    """A fact each provider states: a class attribute of this name."""
    return property(abstractmethod(lambda self: None), doc=description)


class Headless(ABC):
    """What a background run (`vcx -p`) asks of one provider; a module that leaves a piece out cannot be imported."""

    name = piece('The provider as settings, records and --provider name it.')
    label = piece('The provider as he reads it.')
    account = piece('The account it runs on when settings.json lists none of his.')
    automatic = piece('Tried in an automatic run, with its accounts listed in settings.json.')
    shortcut = piece('The flag that picks it first in place of --provider, or None.')
    subscription = piece('Runs on a subscription sign-in, the only kind --subscription-only takes.')
    native_sessions = piece('--resume and a saved session id are its own client\'s.')
    thread_prefix = piece('What a record writes before its session id.')
    kept_until_limit = piece('Only a usage limit moves a task off it: a missing command or sign-in stops the run.')
    web_tools = piece('Can search and fetch the web.')
    environment_prefixes = piece('Variables of an agent session around VCX its runs never inherit, by prefix.')
    metered_variables = piece('API keys that would bill a run outside his subscription.')
    settings = piece('The settings.json keys it adds, with their defaults.')
    ensure_flag = piece('The flag that only checks it can serve now (`ensure`), or None.')

    @abstractmethod
    def add_options(self, parser):
        """The options of its own."""

    @abstractmethod
    def check_options(self, parser, args):
        """Refuses through `parser` the options it cannot combine."""

    @abstractmethod
    def keeps_restricted_tools(self, args):
        """Whether it can keep a run to the explicit file tools of --restricted."""

    @abstractmethod
    def account_environment(self, account):
        """The variables that point its command at an account."""

    @abstractmethod
    def signed_in(self, env):
        """Whether its command holds a subscription sign-in; only asked when `subscription` is true."""

    @abstractmethod
    def limited_elsewhere(self, account, windows, now):
        """Whether a limit VCX's own usage file does not hold stops this account; `windows` is what that file holds."""

    @abstractmethod
    def ensure(self, prefs):
        """Returns once it can serve, else raises ProviderUnavailable."""

    @abstractmethod
    def own_session(self, record_id):
        """The session id VCX gives its runs, kept even when one raised; None when its client gives one."""

    @abstractmethod
    def run(self, runner, account, content, resume):
        """Runs one turn and returns its result; `resume` is its own session id to continue, or None."""
