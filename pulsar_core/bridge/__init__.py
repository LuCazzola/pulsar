"""The computer's side of the control page: state out, requests in, questions, milestone talks.

The runner binds itself here at its start; these modules call its functions through `core`."""


class Core:
    """The runner's functions, looked up at each call."""
    def bind(self, names):
        self.__dict__["_names"] = names

    def __getattr__(self, name):
        try:
            return self.__dict__["_names"][name]
        except KeyError:
            raise AttributeError(f"the runner has no {name}") from None


core = Core()
