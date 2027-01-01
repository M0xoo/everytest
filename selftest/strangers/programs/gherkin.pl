#!/usr/bin/perl
# A format for EveryTest: Gherkin .feature files that drive a terminal.
use strict;
use warnings;
use JSON::PP;

my $wire    = JSON::PP->new->utf8->canonical;
my $literal = JSON::PP->new->ascii->allow_nonref;
sub js { $literal->encode("$_[0]") }

# Step text => the TypeScript it becomes.
my @steps = (
    [ qr/^I run `(.+)`$/,   sub { 'await terminal.run(' . js($_[0]) . ');' } ],
    [ qr/^I submit "(.*)"$/, sub { 'await terminal.submit(' . js($_[0]) . ');' } ],
    [ qr/^I type "(.*)"$/,   sub { 'await terminal.type(' . js($_[0]) . ');' } ],
    [ qr/^I press "(.+)"$/,  sub { 'await terminal.press(' . js($_[0]) . ');' } ],
    [ qr/^I (?:should )?see "(.+)"$/,
      sub { 'await expect(terminal.getByText(' . js($_[0]) . ')).toBeVisible();' } ],
    [ qr/^I (?:should )?not see "(.+)"$/,
      sub { 'await expect(terminal.getByText(' . js($_[0]) . ')).not.toBeVisible();' } ],
    [ qr/^(?:it|the command) (?:should )?exits? with (?:code )?(\d+)$/,
      sub { 'await expect(terminal).toHaveExitCode(' . ($_[0] + 0) . ');' } ],
);

sub parse {
    my ($source) = @_;
    my (@errors, @background, @scenarios, @feature_tags, @tags);
    my ($feature, $current, $section, $examples, $last);
    my $n = 0;
    my $error = sub {
        my ($message, $line, $column) = @_;
        push @errors, { message => $message, line => $line + 0, column => ($column || 1) + 0 };
    };
    for my $raw (split /\n/, $source, -1) {
        $n++;
        (my $text = $raw) =~ s/^\s+|\s+$//g;
        my $column = $raw =~ /^(\s*)/ ? length($1) + 1 : 1;
        next if $text eq '' || $text =~ /^#/;
        if ($text =~ /^@/) {
            $text =~ s/\s+#.*//;
            push @tags, split ' ', $text;
        } elsif ($text =~ /^Feature:\s*(.*)$/) {
            $error->('A file has one Feature', $n, $column) if defined $feature;
            $feature = $1;
            @feature_tags = splice @tags;
            $section = 'description';
        } elsif ($text =~ /^Background:/) {
            $section = 'background';
            $last = undef;
        } elsif ($text =~ /^(?:Scenario Outline|Scenario Template|Scenario|Example):\s*(.*)$/) {
            my $title = $1;
            $current = { title => $title, line => $n, steps => [], rows => [],
                         outline => $text =~ /^Scenario (?:Outline|Template)/ ? 1 : 0,
                         tags => [ @feature_tags, splice @tags ] };
            push @scenarios, $current;
            $section = 'scenario';
            $last = undef;
        } elsif ($text =~ /^(?:Examples|Scenarios):/) {
            if ($current && $current->{outline}) {
                $section = 'examples';
                $examples = { header => undef, tags => [ splice @tags ] };
            } else {
                $error->('Examples belong to a Scenario Outline', $n, $column);
            }
        } elsif ($text =~ /^\|(.*)\|$/) {
            my @cells = map { my $c = $_; $c =~ s/^\s+|\s+$//g; $c =~ s/\\(.)/$1 eq 'n' ? "\n" : $1/ge; $c }
                split /(?<!\\)\|/, $1, -1;
            if (($section || '') ne 'examples') {
                $error->('Data tables are not supported', $n, $column);
            } elsif (!$examples->{header}) {
                $examples->{header} = \@cells;
            } elsif (@cells != @{ $examples->{header} }) {
                $error->('This row has another number of cells than the header', $n, $column);
            } else {
                my %row;
                @row{ @{ $examples->{header} } } = @cells;
                push @{ $current->{rows} }, { values => \%row, line => $n, tags => $examples->{tags} };
            }
        } elsif ($text =~ /^(Given|When|Then|And|But|\*)\s+(.*)$/) {
            my $step = { text => $2, line => $n, column => $column };
            if (($section || '') eq 'background') { push @background, $step }
            elsif (($section || '') eq 'scenario') { push @{ $current->{steps} }, $step }
            else { $error->('A step belongs to a Scenario or the Background', $n, $column) }
        } elsif (($section || '') ne 'description') {
            # Free text is allowed only as a description, before the first step.
            my $described = $section && (($section eq 'scenario' && !@{ $current->{steps} })
                || ($section eq 'background' && !@background));
            $error->("Not understood: $text", $n, $column) unless $described;
        }
    }
    $error->('There is no Feature', 1) unless defined $feature;
    $error->('There is no Scenario', 1) unless @scenarios;
    return ($feature, \@background, \@scenarios, \@errors);
}

sub translate {
    my ($source) = @_;
    my ($feature, $background, $scenarios, $errors) = parse($source);
    my (@code, @lines, %seen, %said);
    my $tests = 0;
    my $emit = sub { push @code, $_[0]; push @lines, $_[1] + 0 };
    $emit->("import { test, expect } from 'everytest';", 1);
    for my $s (@$scenarios) {
        push @$errors, { message => 'A Scenario Outline needs a row of Examples', line => $s->{line}, column => 1 }
            if $s->{outline} && !@{ $s->{rows} };
        for my $row ($s->{outline} ? @{ $s->{rows} } : undef) {
            my $fill = sub {
                my ($t) = @_;
                $t =~ s/<([^<>]+)>/$row && exists $row->{values}{$1} ? $row->{values}{$1} : "<$1>"/ge;
                return $t;
            };
            my $title = ($feature // '') . ' > ' . $fill->($s->{title});
            my $line = $row ? $row->{line} : $s->{line};
            $title .= " (line $line)" if $seen{$title}++;
            my @tags = (@{ $s->{tags} }, $row ? @{ $row->{tags} } : ());
            my $details = @tags ? '{ tag: [' . join(', ', map { js($_) } @tags) . '] }, ' : '';
            $emit->('test(' . js($title) . ", ${details}async ({ terminal }) => {", $line);
            $tests++;
            for my $step (@$background, @{ $s->{steps} }) {
                my $text = $fill->($step->{text});
                my $made;
                for my $known (@steps) {
                    if (my @found = $text =~ $known->[0]) { $made = $known->[1]->(@found); last }
                }
                if (defined $made) {
                    $emit->("  $made", $step->{line});
                } elsif (!$said{"$step->{line} $text"}++) {
                    push @$errors, { message => "Unknown step: $text", line => $step->{line}, column => $step->{column} };
                }
            }
            $emit->('});', $line);
        }
    }
    return { code => '', lines => [], tests => 0, errors => $errors } if @$errors;
    return { code => join("\n", @code) . "\n", lines => \@lines, tests => $tests, errors => [] };
}

sub action {
    my ($name, $params) = @_;
    return { files => [ grep { /\.feature$/ } @{ $params->{files} } ] } if $name eq 'claims';
    return translate($params->{source}) if $name eq 'translate';
    die { code => 'unsupported', message => "No action $name" };
}

$| = 1;
my $sessions = 0;
while (defined(my $input = <STDIN>)) {
    my $request = $wire->decode($input);
    my $method = $request->{method};
    my $result;
    my $ok = eval {
        if ($method eq 'hello') {
            $result = { name => 'gherkin', version => '1.0.0', protocol => 1, kinds => ['format'], options => [],
                actions => [
                    { name => 'claims', kind => 'read', description => 'Which files are .feature files' },
                    { name => 'translate', kind => 'read', description => 'A .feature file as tests' },
                ] };
        } elsif ($method eq 'open') {
            $result = ++$sessions;
        } elsif ($method eq 'call') {
            $result = action($request->{action}, $request->{params} || {});
        }
        1;
    };
    my %reply = (id => $request->{id});
    if ($ok) { $reply{result} = $result }
    else {
        my $e = $@;
        $reply{error} = ref $e ? $e : { code => 'internal', message => (split /\n/, $e)[0] };
    }
    print $wire->encode(\%reply), "\n";
    last if $method eq 'shutdown';
}
