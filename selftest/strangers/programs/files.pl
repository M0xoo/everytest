#!/usr/bin/env perl
# A place for the pictures of an EveryTest server: the same picture is on the disk once.
#
#   <folder>/blobs/<hash>            the bytes, once
#   <folder>/names/<hash of name>    {"name", "blob", "expires"}
#   <folder>/refs/<hash>/<hash of name>   empty, one for each name that has the blob
use strict;
use warnings;
use JSON::PP;
use MIME::Base64 qw(decode_base64 encode_base64);
use Digest::SHA qw(sha256_hex);
use File::Spec;
use File::Path qw(make_path);

my $json = JSON::PP->new->utf8->canonical->allow_nonref;
my %sessions;
my $last = 0;
$| = 1;

sub refuse { die { code => $_[0], message => $_[1] }; }

sub spit {
    my ($path, $bytes) = @_;
    my $new = "$path.$$.new";
    open my $out, '>:raw', $new or refuse('internal', "cannot write $new: $!");
    print {$out} $bytes or refuse('internal', "cannot write $new: $!");
    close $out or refuse('internal', "cannot write $new: $!");
    rename $new, $path or refuse('internal', "cannot rename to $path: $!");
}

sub slurp {
    my ($path) = @_;
    open my $in, '<:raw', $path or do {
        return undef if $!{ENOENT};
        refuse('internal', "cannot read $path: $!");
    };
    local $/;
    my $bytes = <$in>;
    return defined $bytes ? $bytes : '';
}

sub record {
    my ($folder, $key) = @_;
    my $text = slurp("$folder/names/$key");
    return defined $text ? $json->decode($text) : undef;
}

# Takes one name off a blob, and the blob off the disk if it was the last.
sub release {
    my ($folder, $blob, $key) = @_;
    unlink "$folder/refs/$blob/$key";
    # rmdir only works on an empty folder, so it says whether a name is left
    unlink "$folder/blobs/$blob" if rmdir "$folder/refs/$blob";
}

sub forget {
    my ($folder, $key, $old) = @_;
    unlink "$folder/names/$key" or $!{ENOENT} or refuse('internal', "cannot remove a name: $!");
    release($folder, $old->{blob}, $key);
}

sub expired { my ($entry) = @_; return defined $entry->{expires} && time >= $entry->{expires}; }

sub text_of {
    my ($params, $field) = @_;
    my $value = $params->{$field};
    refuse('invalid', "$field has to be a text") unless defined $value && !ref $value;
    return $value;
}

sub key_of {
    my ($name) = @_;
    my $bytes = $name;
    utf8::encode($bytes);
    return sha256_hex($bytes);
}

my %actions = (
    keep => sub {
        my ($folder, $params) = @_;
        my $name = text_of($params, 'name');
        my $bytes = decode_base64(text_of($params, 'bytes'));
        my ($key, $blob) = (key_of($name), sha256_hex($bytes));
        my $old = record($folder, $key);
        make_path("$folder/refs/$blob");
        spit("$folder/refs/$blob/$key", '');
        spit("$folder/blobs/$blob", $bytes) unless -e "$folder/blobs/$blob";
        spit("$folder/names/$key", $json->encode({ name => $name, blob => $blob, expires => $params->{expires} }));
        release($folder, $old->{blob}, $key) if $old && $old->{blob} ne $blob;
        return undef;
    },
    fetch => sub {
        my ($folder, $params) = @_;
        my $key = key_of(text_of($params, 'name'));
        my $entry = record($folder, $key) or return undef;
        if (expired($entry)) { forget($folder, $key, $entry); return undef; }
        my $bytes = slurp("$folder/blobs/$entry->{blob}");
        refuse('internal', 'a picture is gone from the folder') unless defined $bytes;
        return encode_base64($bytes, '');
    },
    drop => sub {
        my ($folder, $params) = @_;
        my $prefix = text_of($params, 'prefix');
        opendir my $dir, "$folder/names" or refuse('internal', "cannot read the names: $!");
        for my $key (grep { /\A[0-9a-f]{64}\z/ } readdir $dir) {
            my $entry = record($folder, $key) or next;
            forget($folder, $key, $entry) if expired($entry) || index($entry->{name}, $prefix) == 0;
        }
        return undef;
    },
);

sub answer {
    my ($request) = @_;
    my $method = $request->{method} // '';
    my $params = $request->{params} // {};
    if ($method eq 'hello') {
        return {
            name => 'once', version => '1.0.0', protocol => 1, kinds => ['files'],
            options => [{ name => 'folder', description => 'Where the pictures are' }],
            actions => [
                { name => 'keep', description => 'Keeps a file' },
                { name => 'fetch', kind => 'read', description => 'What is in a file' },
                { name => 'drop', description => 'Removes files whose names begin alike' },
            ],
        };
    }
    if ($method eq 'open') {
        my $options = $params->{options} // {};
        my $folder = $options->{folder};
        refuse('invalid', 'folder has to be set') unless defined $folder && !ref $folder && length $folder;
        utf8::encode($folder);
        my $directory = $params->{directory} // '.';
        utf8::encode($directory);
        $folder = File::Spec->rel2abs($folder, $directory);
        eval { make_path("$folder/blobs", "$folder/names", "$folder/refs"); 1 }
            or refuse('invalid', "cannot make the folder $folder");
        $sessions{ ++$last } = $folder;
        return $last;
    }
    if ($method eq 'close') { delete $sessions{ $request->{session} // '' }; return undef; }
    if ($method eq 'call') {
        my $folder = $sessions{ $request->{session} // '' } or refuse('closed', 'no such session');
        my $action = $actions{ $request->{action} // '' } or refuse('unsupported', 'no such action');
        return $action->($folder, $params);
    }
    return undef;
}

while (defined(my $line = <STDIN>)) {
    my $request = eval { $json->decode($line) };
    if (ref $request ne 'HASH') { print STDERR "once: a line that is no request\n"; next; }
    my %reply = (id => $request->{id});
    if (eval { $reply{result} = answer($request); 1 }) {
    } else {
        my $error = $@;
        delete $reply{result};
        my $known = ref $error eq 'HASH' ? $error : { code => 'internal', message => "$error" };
        $known->{message} =~ s/\s+/ /g;
        $reply{error} = $known;
    }
    print $json->encode(\%reply), "\n";
    last if ($request->{method} // '') eq 'shutdown';
}
