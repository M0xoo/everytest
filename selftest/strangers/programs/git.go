// everytest-git: Git repositories as something to test, with the git of this computer.
package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync"
	"time"
)

type object = map[string]any

type request struct {
	ID      int    `json:"id"`
	Session int    `json:"session"`
	Method  string `json:"method"`
	Action  string `json:"action"`
	Params  struct {
		Args    []any             `json:"args"`
		Not     bool              `json:"not"`
		Timeout int               `json:"timeout"`
		Options map[string]any    `json:"options"`
		Env     map[string]string `json:"env"`
	} `json:"params"`
}

type coded struct{ code, message string }

func (c coded) Error() string { return c.message }

func invalid(format string, a ...any) error { return coded{"invalid", fmt.Sprintf(format, a...)} }

type repo struct {
	dir  string
	env  []string
	lock sync.Mutex // one change at a time; checks do not hold it
}

var (
	mu    sync.Mutex
	repos = map[int]*repo{}
)

var actions = []object{
	{"name": "directory", "kind": "read", "description": "The folder of the repository"},
	{"name": "write", "kind": "act", "description": "write(path, text): write a file, without committing it"},
	{"name": "commit", "kind": "act", "description": "commit(subject, { name, email }): commit all changes as this author"},
	{"name": "branch", "kind": "act", "description": "branch(name): make a branch here and switch to it"},
	{"name": "switch", "kind": "act", "description": "switch(name): switch to a branch"},
	{"name": "merge", "kind": "act", "description": "merge(name, { name, email }): merge a branch into the current one with a merge commit"},
	{"name": "currentBranch", "kind": "read", "description": "The branch that is checked out"},
	{"name": "log", "kind": "read", "description": "log(branch?): the commits, newest first, each with subject, name and email"},
	{"name": "file", "kind": "read", "description": "file(branch, path): the text of a committed file"},
	{"name": "toHaveCommit", "kind": "expect", "description": "toHaveCommit(branch, subject): the branch has a commit with this subject"},
	{"name": "toHaveFile", "kind": "expect", "description": "toHaveFile(branch, path, text): the committed file has exactly this text, or matches a regular expression"},
	{"name": "view", "kind": "read", "description": "What there is to see"},
}

var options = []object{{"name": "branch", "description": "The first branch, main if there is none"}}

// git runs the computer's git, apart from the configuration of whoever runs the tests.
func (r *repo) git(args ...string) (string, error) {
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, "git", args...)
	cmd.Dir, cmd.Env = r.dir, r.env
	var out, errs bytes.Buffer
	cmd.Stdout, cmd.Stderr = &out, &errs
	if err := cmd.Run(); err != nil {
		text := strings.TrimSpace(errs.String() + " " + out.String())
		if text == "" {
			text = err.Error()
		}
		return "", invalid("git %s: %s", args[0], strings.Join(strings.Fields(text), " "))
	}
	return out.String(), nil
}

func environment(env map[string]string) []string {
	if len(env) == 0 {
		env = map[string]string{}
		for _, pair := range os.Environ() {
			key, value, _ := strings.Cut(pair, "=")
			env[key] = value
		}
	}
	all := []string{}
	for key, value := range env {
		if !strings.HasPrefix(key, "GIT_") {
			all = append(all, key+"="+value)
		}
	}
	return append(all, "GIT_CONFIG_GLOBAL="+os.DevNull, "GIT_CONFIG_NOSYSTEM=1", "GIT_TERMINAL_PROMPT=0", "LC_ALL=C")
}

func open(r request) (any, error) {
	dir, err := os.MkdirTemp("", "everytest-git-")
	if err != nil {
		return nil, err
	}
	first := "main"
	if name, ok := r.Params.Options["branch"].(string); ok && name != "" {
		first = name
	}
	it := &repo{dir: dir, env: environment(r.Params.Env)}
	if _, err := it.git("init", "--quiet", "--initial-branch="+first); err != nil {
		os.RemoveAll(dir)
		return nil, err
	}
	mu.Lock()
	repos[r.ID] = it
	mu.Unlock()
	return r.ID, nil
}

func text(args []any, i int, what string) (string, error) {
	if i < len(args) {
		if s, ok := args[i].(string); ok {
			return s, nil
		}
	}
	return "", invalid("expected %s as argument %d", what, i+1)
}

func name(args []any, i int) (string, error) {
	s, err := text(args, i, "a branch name")
	if err == nil && (s == "" || strings.HasPrefix(s, "-")) {
		err = invalid("%q is not a branch name", s)
	}
	return s, err
}

// person sets who the next git command is from.
func (r *repo) person(args []any, i int) ([]string, error) {
	if i < len(args) {
		if who, ok := args[i].(map[string]any); ok {
			n, _ := who["name"].(string)
			e, _ := who["email"].(string)
			if n != "" && e != "" {
				return []string{"-c", "user.name=" + n, "-c", "user.email=" + e}, nil
			}
		}
	}
	return nil, invalid("expected who it is from, as { name, email }")
}

func (r *repo) inside(path string) (string, error) {
	if !filepath.IsLocal(path) || slices.Contains(strings.Split(filepath.ToSlash(filepath.Clean(path)), "/"), ".git") {
		return "", invalid("%q is not a path inside the repository", path)
	}
	return filepath.Join(r.dir, path), nil
}

type commit struct {
	Subject string `json:"subject"`
	Name    string `json:"name"`
	Email   string `json:"email"`
}

func (r *repo) has(branch string) bool {
	_, err := r.git("rev-parse", "--verify", "--quiet", "refs/heads/"+branch+"^{commit}")
	return err == nil
}

// log of a branch that is not there yet is empty, so that a check can wait for it.
func (r *repo) log(branch string) ([]commit, error) {
	all := []commit{}
	if !r.has(branch) {
		return all, nil
	}
	out, err := r.git("log", "--format=%s%x00%an%x00%ae", "refs/heads/"+branch, "--")
	if err != nil {
		return nil, err
	}
	for _, line := range strings.Split(strings.TrimSuffix(out, "\n"), "\n") {
		if f := strings.Split(line, "\x00"); len(f) == 3 {
			all = append(all, commit{f[0], f[1], f[2]})
		}
	}
	return all, nil
}

func (r *repo) file(branch, path string) (string, bool) {
	out, err := r.git("cat-file", "blob", "refs/heads/"+branch+":"+path)
	return out, err == nil
}

func (r *repo) current() (string, error) {
	out, err := r.git("symbolic-ref", "--short", "HEAD")
	return strings.TrimSpace(out), err
}

// wait tries until met says what it has to, or the time is up.
func wait(r request, met func() (bool, string, error)) error {
	end := time.Now().Add(time.Duration(r.Params.Timeout) * time.Millisecond)
	for {
		ok, seen, err := met()
		if err != nil || ok != r.Params.Not {
			return err
		}
		if !time.Now().Before(end) {
			return coded{"timeout", seen}
		}
		time.Sleep(min(50*time.Millisecond, time.Until(end)))
	}
}

func matcher(expected any) (func(string) bool, string, error) {
	switch v := expected.(type) {
	case string:
		return func(s string) bool { return s == v }, fmt.Sprintf("%q", v), nil
	case map[string]any:
		if source, ok := v["regex"].(string); ok {
			flags, _ := v["flags"].(string)
			prefix := ""
			for _, f := range flags {
				if strings.ContainsRune("ims", f) {
					prefix += string(f)
				}
			}
			if prefix != "" {
				source = "(?" + prefix + ")" + source
			}
			re, err := regexp.Compile(source)
			if err != nil {
				return nil, "", invalid("this regular expression cannot be used: %v", err)
			}
			return re.MatchString, "/" + v["regex"].(string) + "/" + flags, nil
		}
	}
	return nil, "", invalid("expected a text or a regular expression")
}

func (r *repo) check(q request) error {
	args := q.Params.Args
	branch, err := name(args, 0)
	if err != nil {
		return err
	}
	if q.Action == "toHaveCommit" {
		subject, err := text(args, 1, "a subject")
		if err != nil {
			return err
		}
		return wait(q, func() (bool, string, error) {
			commits, err := r.log(branch)
			if err != nil {
				return false, "", err
			}
			subjects := []string{}
			for _, c := range commits {
				subjects = append(subjects, c.Subject)
			}
			found := slices.Contains(subjects, subject)
			seen := fmt.Sprintf("branch %s has no commit %q, it has %q", branch, subject, subjects)
			if found {
				seen = fmt.Sprintf("branch %s has a commit %q", branch, subject)
			}
			return found, seen, nil
		})
	}
	path, err := text(args, 1, "a path")
	if err != nil {
		return err
	}
	if len(args) < 3 {
		return invalid("expected the text as argument 3")
	}
	match, shown, err := matcher(args[2])
	if err != nil {
		return err
	}
	return wait(q, func() (bool, string, error) {
		content, there := r.file(branch, path)
		ok := there && match(content)
		var seen string
		switch {
		case !there:
			seen = fmt.Sprintf("branch %s has no file %s", branch, path)
		case ok:
			seen = fmt.Sprintf("%s on %s matches %s", path, branch, shown)
		default:
			seen = fmt.Sprintf("%s on %s is %q, not %s", path, branch, content, shown)
		}
		return ok, seen, nil
	})
}

func (r *repo) view() (any, error) {
	current, _ := r.current()
	lines := []string{"on " + current}
	graph, err := r.git("log", "--all", "--graph", "--format=%s%d (%an)", "-n", "20")
	if err == nil {
		for _, line := range strings.Split(strings.TrimSpace(graph), "\n") {
			if line != "" {
				lines = append(lines, line)
			}
		}
	}
	status, err := r.git("status", "--porcelain")
	if err == nil && status != "" {
		lines = append(lines, "not committed:")
		lines = append(lines, strings.Split(strings.TrimRight(status, "\n"), "\n")...)
	}
	return object{"title": "Git repository", "lines": lines}, nil
}

func (r *repo) call(q request) (any, error) {
	args := q.Params.Args
	switch q.Action {
	case "toHaveCommit", "toHaveFile":
		return nil, r.check(q)
	case "directory":
		return r.dir, nil
	case "currentBranch":
		return r.current()
	case "view":
		return r.view()
	case "log":
		branch, err := r.current()
		if len(args) > 0 {
			branch, err = name(args, 0)
		}
		if err != nil {
			return nil, err
		}
		return r.log(branch)
	case "file":
		branch, err := name(args, 0)
		if err != nil {
			return nil, err
		}
		path, err := text(args, 1, "a path")
		if err != nil {
			return nil, err
		}
		content, there := r.file(branch, path)
		if !there {
			return nil, invalid("branch %s has no file %s", branch, path)
		}
		return content, nil
	}

	r.lock.Lock()
	defer r.lock.Unlock()
	switch q.Action {
	case "write":
		path, err := text(args, 0, "a path")
		if err != nil {
			return nil, err
		}
		content, err := text(args, 1, "a text")
		if err != nil {
			return nil, err
		}
		full, err := r.inside(path)
		if err != nil {
			return nil, err
		}
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			return nil, err
		}
		return nil, os.WriteFile(full, []byte(content), 0o644)
	case "commit":
		subject, err := text(args, 0, "a subject")
		if err != nil {
			return nil, err
		}
		who, err := r.person(args, 1)
		if err != nil {
			return nil, err
		}
		if _, err := r.git("add", "--all"); err != nil {
			return nil, err
		}
		_, err = r.git(append(who, "commit", "--quiet", "-m", subject)...)
		return nil, err
	case "branch", "switch":
		branch, err := name(args, 0)
		if err != nil {
			return nil, err
		}
		a := []string{"switch", "--quiet"}
		if q.Action == "branch" {
			a = append(a, "-c")
		}
		_, err = r.git(append(a, branch)...)
		return nil, err
	case "merge":
		branch, err := name(args, 0)
		if err != nil {
			return nil, err
		}
		who, err := r.person(args, 1)
		if err != nil {
			return nil, err
		}
		_, err = r.git(append(who, "merge", "--quiet", "--no-ff", "--no-edit", branch)...)
		return nil, err
	}
	return nil, coded{"unsupported", "there is no action " + q.Action}
}

func answer(q request) (any, error) {
	switch q.Method {
	case "hello":
		return object{"name": "git", "version": "1.0.0", "protocol": 1, "options": options, "actions": actions}, nil
	case "open":
		return open(q)
	case "call", "close":
		mu.Lock()
		it := repos[q.Session]
		if q.Method == "close" {
			delete(repos, q.Session)
		}
		mu.Unlock()
		if it == nil {
			return nil, coded{"closed", "the session is gone"}
		}
		if q.Method == "close" {
			return nil, os.RemoveAll(it.dir)
		}
		return it.call(q)
	}
	return nil, nil
}

func main() {
	in := json.NewDecoder(os.Stdin)
	out := json.NewEncoder(os.Stdout)
	var printing sync.Mutex
	var busy sync.WaitGroup
	// Stdin just ends, most often: leave no folder behind.
	defer func() {
		busy.Wait() // a close or an open may still be at work
		mu.Lock()
		defer mu.Unlock()
		for _, r := range repos {
			os.RemoveAll(r.dir)
		}
	}()
	for {
		var q request
		if in.Decode(&q) != nil || q.Method == "shutdown" {
			return
		}
		busy.Add(1)
		go func() {
			defer busy.Done()
			result, err := answer(q)
			reply := object{"id": q.ID, "result": result}
			if err != nil {
				code := "internal"
				var c coded
				if errors.As(err, &c) {
					code = c.code
				}
				reply = object{"id": q.ID, "error": object{"code": code, "message": err.Error()}}
			}
			printing.Lock()
			defer printing.Unlock()
			out.Encode(reply)
		}()
	}
}
