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

type corpusFile struct {
	Policies map[string]string `json:"policies"`
	Cases    []struct {
		ID      string  `json:"id"`
		Policy  string  `json:"policy"`
		Service *string `json:"service"`
		Host    string  `json:"host"`
	} `json:"cases"`
}

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "compat:", err)
		os.Exit(1)
	}
}

func run(args []string) error {
	if len(args) != 2 {
		return fmt.Errorf("usage: compat <acl|wire> <corpus.json>")
	}
	if args[0] == "wire" {
		return runWire(args[1])
	}
	if args[0] != "acl" {
		return fmt.Errorf("unknown mode %q", args[0])
	}
	input, err := os.ReadFile(args[1])
	if err != nil {
		return err
	}
	var corpus corpusFile
	if err := json.Unmarshal(input, &corpus); err != nil {
		return err
	}
	dir, err := os.MkdirTemp("", "smokescreen-acl-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(dir)
	logger := slog.New(slog.NewTextHandler(io.Discard, nil))
	for _, c := range corpus.Cases {
		yaml, ok := corpus.Policies[c.Policy]
		if !ok {
			return fmt.Errorf("%s: unknown policy %q", c.ID, c.Policy)
		}
		path := filepath.Join(dir, "acl.yaml")
		if err := os.WriteFile(path, []byte(yaml), 0o600); err != nil {
			return err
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
				return err
			}
			switch decision.Result {
			case acl.Allow:
				result = "allow"
			case acl.AllowAndReport:
				result = "report"
			case acl.Deny:
				result = "deny"
			default:
				return fmt.Errorf("%s: unknown decision %d", c.ID, decision.Result)
			}
			project = decision.Project
		}
		if _, err := fmt.Printf("%s\t%s\t%s\n", c.ID, result, project); err != nil {
			return err
		}
	}
	return nil
}
