// A thin adapter over the pinned upstream package, with no copied ACL logic.
package main

import (
	"encoding/json"
	"fmt"
	"io"
	"log/slog"
	"os"
	"path/filepath"

	acl "github.com/stripe/smokescreen/v2/pkg/smokescreen/acl/v1"
)

type Corpus struct {
	Policies map[string]string `json:"policies"`
	Cases    []struct {
		ID      string  `json:"id"`
		Policy  string  `json:"policy"`
		Service *string `json:"service"`
		Host    string  `json:"host"`
	} `json:"cases"`
}

func main() {
	if len(os.Args) != 3 {
		panic("usage: compat <acl|wire> <corpus.json>")
	}
	if os.Args[1] == "wire" {
		runWire(os.Args[2])
		return
	}
	if os.Args[1] != "acl" {
		panic("unknown mode")
	}
	input, err := os.ReadFile(os.Args[2])
	if err != nil {
		panic(err)
	}
	var corpus Corpus
	if err := json.Unmarshal(input, &corpus); err != nil {
		panic(err)
	}
	dir, err := os.MkdirTemp("", "smokescreen-acl-")
	if err != nil {
		panic(err)
	}
	defer os.RemoveAll(dir)
	logger := slog.New(slog.NewTextHandler(io.Discard, nil))
	for _, c := range corpus.Cases {
		yaml, ok := corpus.Policies[c.Policy]
		if !ok {
			panic("unknown policy: " + c.Policy)
		}
		path := filepath.Join(dir, "acl.yaml")
		if err := os.WriteFile(path, []byte(yaml), 0600); err != nil {
			panic(err)
		}
		policy, err := acl.New(logger, acl.NewYAMLLoader(path), nil)
		result, project := "load_error", ""
		if err == nil {
			service := ""
			if c.Service != nil {
				service = *c.Service
			}
			decision, err := policy.Decide(acl.DecideArgs{Service: service, Host: c.Host})
			if err != nil {
				panic(err)
			}
			switch decision.Result {
			case acl.Allow:
				result = "allow"
			case acl.AllowAndReport:
				result = "report"
			case acl.Deny:
				result = "deny"
			default:
				panic("unknown decision")
			}
			project = decision.Project
		}
		fmt.Printf("%s\t%s\t%s\n", c.ID, result, project)
	}
}
