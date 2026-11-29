variable "region" {
  description = "AWS region for the demo instance."
  type        = string
  default     = "us-east-1"
}

variable "instance_type" {
  description = "EC2 size. t3.micro is enough for the demo; destroy after."
  type        = string
  default     = "t3.micro"
}

variable "allowed_ssh_cidr" {
  description = "CIDR allowed to SSH. Default open for demo; tighten to your IP."
  type        = string
  default     = "0.0.0.0/0"
}

variable "docker_image" {
  description = "Container to run. GHCR after Step 6; user_data falls back to building from git."
  type        = string
  default     = "ghcr.io/maxwellalexander1/shardgate:latest"
}
