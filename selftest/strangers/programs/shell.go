// everytest-shell: a format for *.test.sh files. Each test_ function is a test.
package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"
)

type obj = map[string]any

type session struct {
	dir string
	env []string
}

var (
	mu       sync.Mutex
	sessions = map[int]session{}
	next     = 1
)

func send(v any) {
	mu.Lock()
	defer mu.Unlock()
	json.NewEncoder(os.Stdout).Encode(v)
}

var testFunc = regexp.MustCompile(`^\s*(?:function\s+(test_\w*)(?:\s*\(\s*\))?|(test_\w*)\s*\(\s*\))`)

type test struct {
	name string
	line int
}

func find(source string) []test {
	var found []test
	at := map[string]int{}
	for i, l := range strings.Split(source, "\n") {
		m := testFunc.FindStringSubmatch(l)
		if m == nil {
			continue
		}
		name := m[1] + m[2]
		// A later definition replaces the earlier one, as in the shell.
		if j, ok := at[name]; ok {
			found[j].line = i + 1
			continue
		}
		at[name] = len(found)
		found = append(found, test{name, i + 1})
	}
	return found
}

func abs(s session, file string) string {
	if filepath.IsAbs(file) {
		return file
	}
	return filepath.Join(s.dir, file)
}

var lineNo = regexp.MustCompile(`line (\d+)`)

func collect(s session, file, source string) obj {
	tests, errors := []obj{}, []obj{}
	cmd := exec.Command("sh", "-n", abs(s, file))
	if out, err := cmd.CombinedOutput(); err != nil {
		line := 1
		if m := lineNo.FindSubmatch(out); m != nil {
			line, _ = strconv.Atoi(string(m[1]))
		}
		message := strings.SplitN(strings.TrimSpace(string(out)), "\n", 2)[0]
		if message == "" {
			message = err.Error()
		}
		errors = append(errors, obj{"message": message, "line": line, "column": 1})
	} else {
		for _, t := range find(source) {
			tests = append(tests, obj{"title": t.name, "line": t.line})
		}
	}
	return obj{"tests": tests, "errors": errors, "read": []string{}, "goes_on": false}
}

type asked struct {
	Index   int     `json:"index"`
	Timeout float64 `json:"timeout"`
}

func run(id int, s session, file string, tests []asked) error {
	path := abs(s, file)
	source, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	all := find(string(source))
	event := func(name string, data obj) { send(obj{"event": name, "session": id, "data": data}) }
	for _, a := range tests {
		if a.Index < 0 || a.Index >= len(all) {
			return fmt.Errorf("%s has no test %d", file, a.Index)
		}
		t := all[a.Index]
		event("began", obj{"index": a.Index})
		var out bytes.Buffer
		cmd := exec.Command("sh", "-c", `. "$1" || exit; "$2"`, "sh", path, t.name)
		cmd.Dir, cmd.Env = s.dir, s.env
		cmd.Stdout, cmd.Stderr = &out, &out
		cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
		cmd.WaitDelay = time.Second
		start := time.Now()
		if err := cmd.Start(); err != nil {
			return err
		}
		done := make(chan error, 1)
		go func() { done <- cmd.Wait() }()
		var limit <-chan time.Time
		if a.Timeout > 0 {
			limit = time.After(time.Duration(a.Timeout) * time.Millisecond)
		}
		message := ""
		select {
		case err := <-done:
			if err != nil {
				message = fmt.Sprintf("%s ended with %v", t.name, err)
			}
		case <-limit:
			syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL)
			<-done
			message = fmt.Sprintf("%s took longer than %.0f ms", t.name, a.Timeout)
		}
		if out.Len() > 0 {
			event("printed", obj{"text": out.String()})
		}
		ended := obj{"index": a.Index, "status": "passed", "duration": time.Since(start).Milliseconds()}
		if message != "" {
			ended["status"] = "failed"
			ended["errors"] = []obj{{"message": message, "file": path, "line": t.line, "column": 1}}
		}
		event("ended", ended)
		if message != "" {
			break
		}
	}
	return nil
}

type params struct {
	Files     []string          `json:"files"`
	File      string            `json:"file"`
	Source    string            `json:"source"`
	Tests     []asked           `json:"tests"`
	Args      []json.RawMessage `json:"args"`
	Directory string            `json:"directory"`
	Env       map[string]string `json:"env"`
}

type request struct {
	ID      int    `json:"id"`
	Method  string `json:"method"`
	Session int    `json:"session"`
	Action  string `json:"action"`
	Params  params `json:"params"`
}

func handle(r request) {
	reply := func(result any) { send(obj{"id": r.ID, "result": result}) }
	fail := func(code, message string) {
		send(obj{"id": r.ID, "error": obj{"code": code, "message": message}})
	}
	switch r.Method {
	case "hello":
		reply(obj{"name": "shell", "version": "1.0.0", "protocol": 1, "kinds": []string{"format"}, "options": []obj{}, "actions": []obj{
			{"name": "claims", "kind": "read", "description": "The files that end in .test.sh"},
			{"name": "collect", "kind": "read", "description": "The test_ functions of a file"},
			{"name": "run", "kind": "act", "description": "Run tests of a file"},
		}})
	case "open":
		s := session{dir: r.Params.Directory, env: os.Environ()}
		for k, v := range r.Params.Env {
			s.env = append(s.env, k+"="+v)
		}
		mu.Lock()
		id := next
		next++
		sessions[id] = s
		mu.Unlock()
		reply(id)
	case "close":
		mu.Lock()
		delete(sessions, r.Session)
		mu.Unlock()
		reply(nil)
	case "shutdown":
		reply(nil)
		os.Exit(0)
	case "call":
		mu.Lock()
		s, ok := sessions[r.Session]
		mu.Unlock()
		if !ok {
			fail("closed", "no such session")
			return
		}
		// The guide does not say whether an action's fields are params or params.args[0].
		p := r.Params
		if len(p.Args) > 0 {
			if err := json.Unmarshal(p.Args[0], &p); err != nil {
				fail("invalid", err.Error())
				return
			}
		}
		switch r.Action {
		case "claims":
			mine := []string{}
			for _, f := range p.Files {
				if strings.HasSuffix(f, ".test.sh") {
					mine = append(mine, f)
				}
			}
			reply(obj{"files": mine})
		case "collect":
			reply(collect(s, p.File, p.Source))
		case "run":
			if err := run(r.Session, s, p.File, p.Tests); err != nil {
				fail("internal", err.Error())
				return
			}
			reply(nil)
		default:
			fail("unsupported", "no action "+r.Action)
		}
	default:
		reply(nil)
	}
}

func main() {
	in := bufio.NewReader(os.Stdin)
	for {
		line, err := in.ReadBytes('\n')
		var r request
		if len(bytes.TrimSpace(line)) > 0 {
			if e := json.Unmarshal(line, &r); e != nil {
				fmt.Fprintln(os.Stderr, "not a request:", e)
			} else if r.Method == "call" {
				go handle(r)
			} else {
				handle(r)
			}
		}
		if err != nil {
			return
		}
	}
}
