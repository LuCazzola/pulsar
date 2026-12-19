# Writing for the human

This binds every text a person reads: the report, a question in `ready-for-human`, a pull request description. The person reads it once, in the morning, with no memory of your session. Text between agents (records, claims) follows `.pulsar/RECORD.md`.

## Sentences

- One fact or one instruction in each sentence. 20 words at most.
- Active voice, present tense: "The test fails on empty input", not "a failure was observed".
- One word for one thing. A name you used stays the same to the end.
- Say the thing itself: the number, the file, the command, the exact error line. "Some tests fail" hides what "3 of 41 tests fail, all in `tests/test_io.py`" shows.
- Words that carry no fact come out: "basically", "in order to", "it is worth noting".

## Shape

- The conclusion comes first. The first line answers "what happened?" or "what do you need from me?".
- Three or more parallel items are a list. Each item is one line.
- A paragraph is three sentences at most.
- A detail stays, one level down: after the line it supports, or behind its `#<n>` or link. Short does not mean vague.
- A question to the human names the options and what each one costs. It can be answered in one line.

## Before you send

Read the text as the person will. Each line must still mean something to someone who did not see your session. A label you invented while working is replaced by what it stands for.
