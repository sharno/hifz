// Package main builds the offline assets, including the word-to-glyph alignment.
package main

import (
	"archive/zip"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"io"
	"io/fs"
	"log"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"time"
	"unicode"
)

const (
	output = "build/generated/mushaf/"
	rev    = "d826d1b6640483ae02707a050774e6b0665ffce2"
	base   = "https://tilawa.dev/v3/"
)

func check(err error) {
	if err != nil {
		log.Fatal(err)
	}
}

func save(path string, data []byte) {
	check(os.MkdirAll(filepath.Dir(path), 0755))
	check(os.WriteFile(path, data, 0644))
}

func fetch(name, url, hash string) []byte {
	path := "build/downloads/" + name
	data, err := os.ReadFile(path)
	if err != nil || fmt.Sprintf("%x", sha256.Sum256(data)) != hash {
		log.Print("Fetching ", url)
		client := http.Client{Timeout: 5 * time.Minute}
		res, err := client.Get(url)
		check(err)
		defer res.Body.Close()
		if res.StatusCode != http.StatusOK {
			log.Fatal(url, res.Status)
		}
		data, err = io.ReadAll(res.Body)
		check(err)
		if fmt.Sprintf("%x", sha256.Sum256(data)) != hash {
			log.Fatal("Unexpected checksum for ", name)
		}
		save(path, data)
	}
	return data
}

type Page struct {
	Lines []struct {
		Type, Surah, Text, QpcV2 string
		Words                    []struct{ Location, Word, QpcV2 string }
	}
}
type Reference struct {
	Ayahs []struct {
		S, A int
		W    []string
	}
}

func main() {
	if len(os.Args) == 2 && os.Args[1] == "-test-clip" {
		save("build/generated/clip/yasin.wav", fetch("yasin.wav", "https://raw.githubusercontent.com/yazinsai/tilawa/2b798a8af85a3f158fbffaf20c56549d3bf79c46/packages/tilawa-flutter/example/assets/yasin-16k.wav", "bf1be2d1d9e444214cc192cecadd2c5ec64daa8d12e134edd36db5f46ccb3dd7"))
		return
	}
	fetch("mushaf.zip", "https://codeload.github.com/zonetecde/mushaf-layout/zip/"+rev, "802fc02de2f640e7e9e3f7572f42a3248e174f8c7a96a0f523e13dd017f15d67")
	archive, err := zip.OpenReader("build/downloads/mushaf.zip")
	check(err)
	defer archive.Close()
	read := func(name string) []byte {
		b, err := fs.ReadFile(archive, "mushaf-layout-"+rev+"/"+name)
		check(err)
		return b
	}
	save(output+"basmala.ttf", read("fonts/QPC2/QPC2BSML.ttf"))
	save(output+"titles.ttf", read("fonts/Surahs.ttf"))
	ref := fetch("ref-v3.json", base+"reference/ref-v3.json", "9e9cdfa8e6cf394306b0980d9a0db33040aa187fbb1ad2c797271eaf555ed077")
	save(output+"offline/reference/ref-v3.json", ref)
	for id, hash := range map[string]string{
		"tilawa-v3-lite-c16-l256-int8":   "532f6195f75e4801ce4f99797de891debc5dc6bde27d9cfc4d9a8ab87409533a",
		"tilawa-v5-word-microscope-int8": "419d9d508b8898e015043e64611961d63cbcee956f963f965b62f63827058013",
	} {
		save(output+"offline/"+id+"@1/model.onnx", fetch(id+".onnx", base+"models/"+id+"/1/model.onnx", hash))
	}

	var reference Reference
	check(json.Unmarshal(ref, &reference))
	if len(reference.Ayahs) != 6236 {
		log.Fatal("Incomplete reference")
	}
	var chapters strings.Builder
	names := make(map[string]string)
	ayah, word := 0, 0
	for page := 1; page <= 604; page++ {
		var p Page
		check(json.Unmarshal(read(fmt.Sprintf("mushaf/QPC2/page-%03d.json", page)), &p))
		var rows strings.Builder
		for i, line := range p.Lines {
			switch line.Type {
			case "surah-header":
				names[line.Surah] = strings.TrimPrefix(line.Text, "سورة ")
				fmt.Fprintf(&rows, "%d\tH\t%s\n", i, line.Surah)
			case "basmala":
				fmt.Fprintf(&rows, "%d\tB\t%s\n", i, line.QpcV2)
			case "text":
				for _, w := range line.Words {
					a := reference.Ayahs[ayah]
					// A chapter title can be the last line of the preceding page.
					// The picker must open the first recitable word.
					if a.A == 1 && word == 0 {
						id := fmt.Sprintf("%03d", a.S)
						if names[id] == "" {
							log.Fatal("Missing surah header ", id)
						}
						fmt.Fprintf(&chapters, "%s\t%d\t%s\n", id, page, names[id])
					}
					if !strings.HasPrefix(w.Location, fmt.Sprintf("%d:%d:", a.S, a.A)) {
						log.Fatal("Misaligned ayah ", w.Location)
					}
					raw := []rune(strings.ReplaceAll(w.QpcV2, " ", ""))
					marker := strings.IndexFunc(w.Word, unicode.IsDigit) >= 0
					glyphs := raw
					if marker {
						glyphs = raw[:len(raw)-1]
					}
					// QPC joins two Tilawa words at these four positions, with one glyph per word.
					for _, g := range tokens(w.Location, glyphs) {
						if word >= len(a.W) {
							log.Fatal("Extra word at ", w.Location)
						}
						fmt.Fprintf(&rows, "%d\tW\t%s\t%d\t%d\t%d\t%s\n", i, g, a.S, a.A, word+1, a.W[word])
						word++
					}
					if marker {
						if word != len(a.W) {
							log.Fatal("Misaligned word count at ", w.Location)
						}
						fmt.Fprintf(&rows, "%d\tM\t%c\n", i, raw[len(raw)-1])
						word = 0
						ayah++
					}
				}
			default:
				log.Fatal(line.Type)
			}
		}
		save(fmt.Sprintf("%spages/%d.tsv", output, page), []byte(rows.String()))
		path := fmt.Sprintf("%spages/%d.woff2", output, page)
		save(path, read(fmt.Sprintf("fonts/QPC2/p%03d.woff2", page)))
		check(exec.Command("woff2_decompress", path).Run())
		check(os.Remove(path))
	}
	if ayah != len(reference.Ayahs) || strings.Count(chapters.String(), "\n") != 114 {
		log.Fatal("Incomplete mushaf")
	}
	save(output+"chapters.tsv", []byte(chapters.String()))
}

func tokens(location string, glyphs []rune) []string {
	if len(glyphs) == 0 {
		return nil // An ayah marker on its own line.
	}
	switch location {
	case "2:181:3", "8:6:4", "13:37:8", "37:130:3":
		return strings.Split(string(glyphs), "")
	default:
		return []string{string(glyphs)}
	}
}
