# Input and focus

SLT owns Tab/Shift+Tab focus, mouse hit tests, text selection and terminal input. Widgets consume typing before ordinary global actions. Source and action identities survive prior-frame layout; a changed modal/list must settle before activating its old coordinates.

| Action | Input |
| --- | --- |
| Conversations / human questions | A / B buttons; F2 |
| Commands and keyboard help | Ctrl+P or F1; ? button; /help |
| Switch conversation | Search button; Ctrl+F; /search |
| Native content search | Search T3 from the switcher; /search QUERY |
| Focus next / previous control | Tab / Shift+Tab |
| Show / hide conversation list | F3; /sidebar |
| Show / hide context | F4; /inspector |
| Next / previous pane | F6 / Shift+F6 |
| Open conversation | Navigator Enter or click; internal tab |
| Prompt newline | Enter |
| Rex Send | Ctrl+Enter |
| Other send events, when forwarded | Cmd+Enter, Shift+Enter, Cmd+Shift+Enter |
| Portable Send | Ctrl+] or Ctrl+\ |
| Native Stop and queue hold | Ctrl+S; Stop button |
| Native requests | Ctrl+Y; Questions button |
| Model / effort | Current model / effort controls; /model, /effort |
| Copy exact thread ID | Cmd+I / Ctrl+I where delivered; Copy ID button |
| Select / copy editor text, if forwarded | Cmd+A/C or Ctrl+A/C; focused editor selection |
| Copy whole active draft | Ctrl+Alt+C outside modals; /copy-draft |
| Scroll focused transcript | Unmodified Up/Down or PageUp/PageDown |
| Settle native thread | Ctrl+T; /settle |
| Restore settled thread | /unsettle |
| Close tab, retain draft | Cmd+W / Ctrl+W where delivered; tab close button |
| Editing key reference | Editor keys in Commands; /editor-keys |
| Save and exit | Ctrl+Q; /quit |

Commands and F1 open the same compact, searchable action list. Each action shows its supported shortcut on the same line; the selected action supplies its description. Editor keys lists selection, copy, newline and focus gestures. Unbound actions have no placeholder shortcut.

Closing Commands returns to the pane you were using, including after a resize.
The conversation switcher ranks recently opened matches first when scores tie.
It accepts project and environment IDs as well as names and thread IDs.

Rex shows pane status for a running attached conversation or a supported
native request. When the source leaves its live view, t3oxide clears that
status. Drafts, transcripts and request text stay out of the status report.

The application accepts richer send key events when the terminal forwards them. Physical Ctrl+Enter on M1 Rex dispatches once without creating a pane. Existing Rex Cmd+Enter creates a pane; its global binding is preserved. M4 finished-client verification remains a separate acceptance gate. Ctrl+I is Tab in legacy terminals; use Copy ID there.

For Mac editor selection/copy on configured Rex clients, open View → Command Palette… (Cmd+Shift+P) and choose **Enter T3oxide Editing**. Cmd+A must visibly select the focused editor text before Cmd+C. Escape exits this manual, client-wide mode; exit before switching panes or leaving the editor. Ordinary terminal selection/copy and pane shortcuts resume outside the mode. Native M1 acceptance verified palette focus return and exact multiline Unicode clipboard bytes; no automatic editor-focus integration is claimed.

The prompt grows with its wrapped text up to one third of the conversation height, with a 12-row maximum. Typing `/` at the start of a prompt opens completion above the input. Up/Down selects; Enter consumes the command without adding a newline or sending. Commands needing arguments open their native review controls. Esc returns to unsent text; `//` permits literal slash text. Pasted slash commands and pasted newlines remain text. Copy, cut, paste, word movement and undo use SLT's editor support when the terminal forwards their key events.

Ctrl+Alt+C copies the complete active draft without moving its caret or selection. It is disabled while a modal owns input. The focused editor consumes ordinary copy only with a selection. An unselected or
unfocused Ctrl+C does not copy an editor draft or exit the client. Terminal
forwarding, OS clipboard receipt and actual focus remain separate native checks.

Forms retain drafts when dismissed, changed or cancelled at the source. A single offered answer saves and advances; multiple-choice questions keep Next. Submit answers is a separate native mutation. Widget-local completion never indicates delivery. An acknowledgement must match the original source revision and operation identity. Changed-source drafts remain recoverable.

## Recovery

Disconnect and client exit never stop accepted native work or retry a mutation. Recovery keeps the original ID and exact payload. Stop uses an independent lane. Uncertain answers stay uncertain until an explicit reconciliation returns the matching receipt.

Sending starts a separate next draft after the original operation and attempted
text are saved. A delayed acknowledgement, rejection or uncertain result cannot
append to or overwrite that draft. Rejected text remains in Prompt recall;
uncertain operations remain in Unconfirmed actions with their original payload.

Unconfirmed actions are distinct from saved drafts. Check or retry original action reconciles its original ID; Inspect exact payload shows every retained field. Clear local record is an explicit local deletion after checking native outcome; it never cancels native work.
