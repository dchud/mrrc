#!/usr/bin/env python3
"""BIBFRAME configuration options example.

This example demonstrates:
- Using BibframeConfig to customize conversion behavior
- Setting custom base URIs
- Identifying agents and subjects by their authority URIs
- Serializing to each RDF format
"""

import mrrc


def main():
    # Create a sample MARC record
    leader = mrrc.Leader()
    leader.record_type = "a"  # language material
    leader.bibliographic_level = "m"  # monograph
    record = mrrc.Record(leader=leader)

    # Add control fields
    record.add_control_field("001", "config-example")
    record.add_control_field("008", "040520s2023    xxu           000 0 eng  ")

    # Add title
    field_245 = mrrc.Field(tag="245", indicator1="1", indicator2="0")
    field_245.add_subfield("a", "Configuration Example /")
    field_245.add_subfield("c", "by Demo User.")
    record.add_field(field_245)

    # Add author with an authority record number (LCCN) in $0
    field_100 = mrrc.Field(tag="100", indicator1="1", indicator2=" ")
    field_100.add_subfield("a", "Twain, Mark,")
    field_100.add_subfield("d", "1835-1910.")
    field_100.add_subfield("0", "(DLC)n  79021164")
    record.add_field(field_100)

    print("=== BIBFRAME Configuration Options ===\n")

    # Configuration 1: Default settings
    print("Configuration 1: Default Settings")
    config1 = mrrc.BibframeConfig()
    graph1 = mrrc.marc_to_bibframe(record, config1)
    print(f"  Triples: {len(graph1)}")
    rdf1 = graph1.serialize("ntriples")
    print(f"  First triple: {rdf1.split(chr(10))[0][:80]}...\n")

    # Configuration 2: Custom base URI
    print("Configuration 2: Custom Base URI")
    config2 = mrrc.BibframeConfig()
    config2.set_base_uri("http://mylib.org/catalog/")
    graph2 = mrrc.marc_to_bibframe(record, config2)
    print(f"  Triples: {len(graph2)}")
    rdf2 = graph2.serialize("ntriples")
    print(f"  First triple: {rdf2.split(chr(10))[0][:80]}...\n")

    # Configuration 3: Different output formats (chosen at serialize time)
    print("Configuration 3: Output Format Options")
    config3 = mrrc.BibframeConfig()
    graph3 = mrrc.marc_to_bibframe(record, config3)

    formats = [
        ("rdf-xml", "RDF/XML (W3C standard)"),
        ("ntriples", "N-Triples (simple, line-based)"),
        ("turtle", "Turtle (readable, prefixed)"),
        ("jsonld", "JSON-LD (JSON representation)"),
    ]

    for fmt, description in formats:
        try:
            output = graph3.serialize(fmt)
            print(
                f"  {fmt:12} ({description}): {len(output):6} bytes"
            )
        except Exception as e:
            print(f"  {fmt:12}: Error - {e}")

    # Configuration 4: Authority linking (on by default)
    print("\nConfiguration 4: Authority Linking")
    agent_type = "<http://id.loc.gov/ontologies/bibframe/Person>"
    for enabled in (True, False):
        config4 = mrrc.BibframeConfig()
        config4.set_authority_linking(enabled)
        graph4 = mrrc.marc_to_bibframe(record, config4)
        agents = [s for s, _, o in graph4.triples() if o == agent_type]
        print(f"  authority_linking={enabled}: agent node {agents[0]}")

    print("\n=== Best Practices ===")
    print("\n1. Base URI Configuration")
    print("   - Use organization-specific base URI for consistency")
    print("   - Example: http://library.example.org/bibframe/")
    print("   - Ensures URIs are stable and resolvable")

    print("\n2. Output Format Selection")
    print("   - RDF/XML: Compatibility with RDF tools")
    print("   - Turtle: Human-readable development/debugging")
    print("   - JSON-LD: Modern web applications")
    print("   - N-Triples: Triple stores and databases")

    print("\n3. Authority Linking")
    print("   - On by default, as in the Library of Congress converter")
    print("   - Agents and subjects with an identifier in $0 or $1 (a URI,")
    print("     a (DLC) LCCN, or a FAST or GND number) become a URI node")
    print("   - A person with an LC name authority becomes its")
    print("     id.loc.gov/rwo/agents/ URI, as in marc2bibframe2")
    print("   - set_authority_linking(False) keeps blank nodes")

    print("\n4. BFLC Extensions")
    print("   - On by default, for Library of Congress compatibility")
    print("   - Adds admin metadata and bflc:PrimaryContribution")
    print("   - set_include_bflc(False) leaves them out")

    print("\n✓ Configuration example complete!")


if __name__ == "__main__":
    main()
